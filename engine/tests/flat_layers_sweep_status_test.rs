//! Tests de `engine::flat_layers::sweep_status` (lote F1-A, tarea 1A.3): el estado del
//! barrido contra un MODELO INGENUO O(n) en secuencias deterministas, con un comparador
//! CONTEXTUAL (depende de la altura `y` del barrido, como el de Flat-Folder).

use engine::flat_layers::sweep_status::SweepStatus;

struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        self.0 >> 11
    }
    fn unit(&mut self) -> f64 {
        self.next() as f64 / (1u64 << 53) as f64
    }
}

/// Rectas `x = a·(1 + K·y)`: no se cruzan nunca (mismo factor para todas), pero su
/// posición depende de la altura del barrido.
const K: f64 = 0.01;
const EPS: f64 = 0.5;

fn x_at(a: f64, y: f64) -> f64 {
    a * (1.0 + K * y)
}

/// `comp(sonda, elemento)` de Flat-Folder: <0 si la sonda queda a la izquierda.
fn comp(px: f64, a: f64, y: f64) -> i32 {
    let d = px - x_at(a, y);
    if d.abs() < EPS {
        0
    } else if d < 0.0 {
        -1
    } else {
        1
    }
}

/// Modelo ingenuo: vector ordenado por `a`, todo por recorrido lineal.
#[derive(Default)]
struct Naive {
    items: Vec<u32>, // ordenado por a creciente
}

impl Naive {
    fn find(&self, a: &[f64], px: f64, y: f64) -> Option<u32> {
        self.items.iter().copied().find(|&e| comp(px, a[e as usize], y) == 0)
    }
    fn insert(&mut self, a: &[f64], id: u32, px: f64, y: f64) -> Option<u32> {
        if let Some(e) = self.find(a, px, y) {
            return Some(e);
        }
        let pos = self
            .items
            .iter()
            .position(|&e| comp(px, a[e as usize], y) < 0)
            .unwrap_or(self.items.len());
        self.items.insert(pos, id);
        None
    }
    fn next_idx(&self, a: &[f64], px: f64, y: f64) -> Option<usize> {
        self.items.iter().position(|&e| comp(px, a[e as usize], y) < 0)
    }
    fn prev_idx(&self, a: &[f64], px: f64, y: f64) -> Option<usize> {
        self.items.iter().rposition(|&e| comp(px, a[e as usize], y) > 0)
    }
}

#[test]
fn el_estado_del_barrido_coincide_con_el_modelo_ingenuo() {
    let mut rng = Lcg(0xA11CE);
    let mut a: Vec<f64> = Vec::new(); // a por id
    let mut st: SweepStatus<u32> = SweepStatus::new();
    let mut model = Naive::default();
    let mut y = 0.0;
    let mut checked = [0usize; 6];
    for step in 0..20_000 {
        y += rng.unit() * 0.001; // el barrido avanza
        let px = 1.0 + rng.unit() * 600.0 * (1.0 + K * y);
        let cmp = |ids: &[f64]| {
            let ids = ids.to_vec();
            move |e: &u32| comp(px, ids[*e as usize], y)
        };
        match rng.next() % 6 {
            0 | 1 => {
                // insertar una recta nueva que pasa por (px, y)
                let id = a.len() as u32;
                a.push(px / (1.0 + K * y));
                let got = st.insert(id, cmp(&a));
                let want = model.insert(&a, id, px, y);
                assert_eq!(got, want, "insert en el paso {step}");
                if want.is_some() {
                    a.pop(); // no se insertó: el id no existe
                }
                checked[0] += 1;
            }
            2 => {
                let got = st.next(cmp(&a));
                let want = model.next_idx(&a, px, y).map(|i| model.items[i]);
                assert_eq!(got, want, "next en el paso {step}");
                checked[1] += 1;
            }
            3 => {
                let got = st.prev(cmp(&a));
                let want = model.prev_idx(&a, px, y).map(|i| model.items[i]);
                assert_eq!(got, want, "prev en el paso {step}");
                checked[2] += 1;
            }
            4 => {
                let got = st.remove_next(cmp(&a));
                let want = model.next_idx(&a, px, y).map(|i| model.items.remove(i));
                assert_eq!(got, want, "remove_next en el paso {step}");
                checked[3] += 1;
            }
            _ => {
                let (got, want);
                if step % 2 == 0 {
                    got = st.remove_prev(cmp(&a));
                    want = model.prev_idx(&a, px, y).map(|i| model.items.remove(i));
                } else {
                    got = st.remove(cmp(&a));
                    want = model.find(&a, px, y);
                    if let Some(e) = want {
                        model.items.retain(|&x| x != e);
                    }
                }
                assert_eq!(got, want, "remove/remove_prev en el paso {step}");
                checked[4] += 1;
            }
        }
        assert_eq!(st.as_slice(), model.items.as_slice(), "contenido en el paso {step}");
        assert_eq!(st.len(), model.items.len());
    }
    assert!(checked.iter().take(5).all(|&n| n > 500), "cobertura de operaciones: {checked:?}");
    assert!(st.len() > 10, "la secuencia debe dejar elementos vivos");
}

#[test]
fn vacio_y_un_elemento() {
    let mut st: SweepStatus<u32> = SweepStatus::new();
    assert!(st.is_empty());
    assert_eq!(st.next(|_| -1), None);
    assert_eq!(st.prev(|_| 1), None);
    assert_eq!(st.remove_next(|_| -1), None);
    assert_eq!(st.insert(7, |_| 0), None); // vacío: se inserta
    assert_eq!(st.insert(8, |e| if *e == 7 { 0 } else { 1 }), Some(7)); // equivalente
    assert_eq!(st.len(), 1);
    assert_eq!(st.next(|_| 1), None); // la sonda es mayor que todo
    assert_eq!(st.prev(|_| 1), Some(7));
    assert_eq!(st.remove_prev(|_| 1), Some(7));
    assert!(st.is_empty());
}
