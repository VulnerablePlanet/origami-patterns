# Relación analítica del vértice grado 4 plano-plegable

Derivación de la relación cerrada entre los ángulos diédricos de un vértice
interior de grado 4 que cumple Kawasaki, con un par de creases **colineales**
(una recta que atraviesa el vértice) y un par de creases en **zigzag**. Es la
base para generar `target_fold_angle` MUTUAMENTE CONSISTENTES en las fixtures
Miura y para el test de integración de `bar_hinge_solve`.

Implementación de referencia: `engine/src/analytic.rs`.

## 1. Planteamiento

Sea un vértice interior con cuatro creases de pliegue en orden ciclico
`c1, c2, c3, c4` y ángulos sectoriales `α1, α2, α3, α4` entre creases
consecutivas (`αi` entre `ci` y `ci+1`). Cada crease tiene un ángulo diédrico
(ángulo de pliegue) `ρi`, con la convención del proyecto: valle positivo,
montaña negativa.

Condición de Kawasaki (plano-plegabilidad):

```
α1 + α3 = α2 + α4 = π
```

Geometría específica de las fixtures (vértice simétrico respecto de la recta
colineal): `c1` y `c3` son **colineales** (direcciones antipodales, forman una
recta), y `c2`, `c4` son el par **zigzag** (imágenes especulares respecto de esa
recta). Los sectores quedan en pares adyacentes iguales:

```
α1 = α4 = π − β      (sector grande)
α2 = α3 = β          (sector pequeño)
```

donde `β` es el ángulo sectorial pequeño, adyacente a la vez a una crease
colineal y a una zigzag. En las fixtures `single_vertex_miura.json` y el vértice
interior de `miura_3x3.json`, `β = atan(1/0.3) = atan(10/3) ≈ 1.27934 rad`
(≈ 73.3°), con `cos β = 0.3/√1.09 ≈ 0.28735`.

## 2. Cierre del lazo (holonomía del vértice)

La condición de plegado rígido consistente alrededor del vértice es que la
**holonomía** sea la identidad. Recorriendo los paneles en orden ciclico, cada
panel se obtiene del anterior por una rotación de plegado alrededor de la recta
de la crease compartida. Expresadas en coordenadas materiales (direcciones del
papel SIN plegar), esas rotaciones se componen y, al volver al panel de partida,
deben cerrar:

```
R(û1, ρ1) · R(û2, ρ2) · R(û3, ρ3) · R(û4, ρ4) = I
```

donde `ûi` es la dirección plana (2D, embebida en z = 0) de la crease `ci` y
`R(û, ρ)` es la rotación de ángulo `ρ` alrededor del eje `û` (Rodrigues). Esta es
la formulación de holonomía usada en la verificación numérica
(`loop_closure_is_identity_over_dense_sweep`): se construye el producto con las
direcciones REALES de la fixture y se exige `‖R − I‖∞ < 1e-12`.

Derivación de la forma `R(ûi, ρi)`: si `Ai` es la orientación global del panel
`Fi` y cruzamos la crease `ci` (dirección espacial `Ai−1 ûi`), entonces
`Ai = R(Ai−1 ûi, ρi) · Ai−1 = Ai−1 · R(ûi, ρi)`, usando
`R(A v, θ) = A R(v, θ) A⁻¹`. Componiendo `A4 = A0 · ∏ R(ûi, ρi)`; el cierre
`A4 = A0` da la condición anterior.

## 3. Sistema de rotaciones y fórmula cerrada

Para obtener la relación explícita conviene el modelo de **cuadrilátero
esférico**: cortando la configuración plegada con una esfera unidad centrada en
el vértice, cada crease es un punto `Pi` y cada sector un arco de longitud `αi`.
El ángulo interior del cuadrilátero esférico en `Pi` es `θi = π − ρi`.

Trazando la diagonal `P1P3` (longitud `d`) y aplicando la ley del coseno
esférica en los triángulos `P1P2P3` y `P1P4P3`, con las sustituciones de
Kawasaki (`cos α3 = −cos α1`, `sin α3 = sin α1`, etc.) se obtiene
`cos ρ2 = cos ρ4`. Por la simetría especular del vértice (la diagonal `P1P3` es
el eje de simetría), el par zigzag comparte magnitud. Analogamente, la diagonal
`P2P4` da `cos ρ1 = cos ρ3` para el par colineal.

Para la magnitud, se elimina la diagonal `d` entre las dos ecuaciones del
triángulo `P1P2P3` (dos lados fijos `α1 = π − β`, `α2 = β`; el tercer lado `d` es
libre). Con `θ1 = 2β1` (la diagonal biseca el ángulo interior por simetría) y
`cos β1 = sin(ρ1/2)`:

```
sin(ρ1/2) = cot(β) · cot(d/2)
cos d      = −cos²β − sin²β · cos ρ2
```

Sustituyendo `cot²(d/2) = (1+cos d)/(1−cos d)` y simplificando con
`cos ρ2 = 1 − 2 sin²(ρ2/2)`:

```
sin²(ρ1/2) = cos²β · sin²(ρ2/2) / (1 − sin²β · sin²(ρ2/2))
cos²(ρ1/2) = (1 − sin²(ρ2/2)) / (1 − sin²β · sin²(ρ2/2))
```

Dividiendo, los denominadores se cancelan y queda la **relación cerrada**:

```
        tan(ρ_col / 2) = cos(β) · tan(ρ_zig / 2)
```

donde `ρ_col` es el ángulo de una crease colineal y `ρ_zig` el de una crease
zigzag. Como `0 < cos β < 1`, la crease colineal SIEMPRE se pliega menos que la
zigzag. La verificación numérica confirma la fórmula: el producto de holonomía
con las direcciones reales de la fixture da residuo `≈ 7.2e-16` en un barrido
denso de 4000 pasos.

## 4. Estructura de signos y dominio de validez

La única rama de plegado rígido **suave que arranca del estado plano**
(`ρi = 0`) tiene la estructura de signos:

```
par COLINEAL:  ρ_col_2 = −ρ_col_1     (misma magnitud, signo OPUESTO)
par ZIGZAG:    ρ_zig_2 =  ρ_zig_1     (misma magnitud, MISMO signo)
```

Es decir, de las dos colineales una es montaña y otra valle; las dos zigzag
comparten tipo. Con Maekawa (|M − V| = 2) esto da el patrón 3-1 esperado, pero
con la crease minoritaria (única valle o única montaña) sobre una crease
COLINEAL, no sobre una zigzag.

**Rama singular (no usable):** el patrón alternativo "colineales del mismo tipo +
zigzag opuestas" solo cierra la holonomía cuando `ρ_col = ±π` (creases
colineales totalmente plegadas, papel sobre papel). Esa rama está DESCONECTADA
del estado plano (`ρ_col ≡ ±π` constante) y por tanto NO es alcanzable por una
trayectoria de plegado rígido. Un conjunto de targets con esa estructura y
`|ρ_col| < π` es geométricamente inconsistente y debe hacer fallar al solver.

Dominio de validez de la fórmula:
- Vértice grado 4 con exactamente un par colineal y simetría especular respecto
  de esa recta (sectores `π−β, β, β, π−β`).
- `ρ_zig ∈ (−π, π)` (se excluye la singularidad `±π` de plegado total).
- `β ∈ (0, π/2)` para que `cos β > 0` (sector pequeño estricto).

## 5. Generación de targets consistentes

Se fija la crease conductora (una zigzag) en un valor exacto razonable y se
calculan las demás:

1. `ρ_zig := −π/2` (montaña profunda; valor provisional de las fixtures).
2. La otra zigzag toma el mismo valor `−π/2`.
3. Las dos colineales: `ρ_col = 2·atan(cos β · tan(ρ_zig/2)) = ∓0.559618631…`,
   una montaña (`−0.559618631424978…`) y otra valle (`+0.559618631424978…`).

Con `ρ_zig = −π/2` y `cos β = 0.28734788556634561`:

```
ρ_col = 2·atan(0.28734788556634561 · tan(−π/4))
      = 2·atan(−0.28734788556634561)
      = −0.55961863142497825      (colineal montaña)
+0.55961863142497825             (colineal valle)
```

Estos son los `target_fold_angle` refinados de `single_vertex_miura.json` y del
vértice interior de `miura_3x3.json` (misma geometría → mismos valores). La
función `engine::analytic::dihedrals_driven_by_zigzag` encapsula este cálculo.
