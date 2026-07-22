# ADR-0003 — Cortes kirigami: cirugía topológica en planarize, no casos especiales en el solver

- **Estado:** aceptada (Fase 6.2, 2026-07-22).
- **Contexto:** la investigación (§3, Kirigami) modela los cortes como
  "aristas no conectadas físicamente: cada panel se trata como independiente
  y el motor los trata como fronteras libres". Un corte NO es una bisagra
  con ángulo 0 — eso mantendría las orillas rígidamente pegadas, lo contrario
  de cortar.

## Decisión

`CreaseAssignment::Cut` en el formato + **cirugía de duplicación de vértices
en `planar::apply_cuts`** (paso 7 del pipeline, tras la extracción de caras):

1. En cada vértice tocado por un corte, las caras incidentes se agrupan en
   componentes conectadas SOLO por creases no-corte. Más de una componente ⇒
   el vértice se duplica (una copia por componente). Una sola (la punta
   interior de una ranura) ⇒ se comparte: el papel sigue unido alrededor de
   la punta. Todo vértice de corte queda `is_boundary = true`.
2. Cada crease `Cut` se reemplaza por **dos labios** (uno por cara
   adyacente), cada uno con los vértices de su lado y una ÚNICA cara.

Con eso el solver de aguas abajo funciona **sin ningún caso especial**: el
cierre de lazos nunca se evalúa en vértices de corte (son frontera), y el
BFS de reconstrucción de `bar_hinge` no propaga a través del corte (un labio
con una sola cara no conecta nada).

## Fronteras de tipo (alcance v1, cada una con test)

- **`CutDisconnectsPaper`** — cortes que parten el papel en piezas sueltas
  (todo corte borde-a-borde en un disco). El papel debe seguir siendo UNA
  pieza; una pieza suelta flotando en silencio sería el tipo de mentira que
  el principio nº 1 del repo prohíbe.
- **`CutTooShort`** — un corte de un solo tramo con ambos extremos anclados
  y sin duplicar: sus dos labios serían idénticos y actuaría como bisagra
  LIBRE, no como corte.
- **`DanglingCrease` (regla existente, sin excepción)** — un corte con la
  punta en papel virgen crea caras no simples (la cara rodearía la ranura
  pasando dos veces por ella); soportarlo exige extracción de caras
  consciente de ranuras (fase futura). v1: los extremos de un corte deben
  terminar en el borde o en otros pliegues/cortes.
- **Defensas de `bar_hinge`** para CPs externos sin cirugía:
  `CutAtInteriorVertex` (un corte con vértice interior contaminaría el
  cierre de lazos como conector rígido) y `DisconnectedFaces`.

## Consecuencias

- La física es honesta por construcción: el fixture "libro con ranura"
  (montaña + corte hasta ella) tiene 2 GDL reales y el pipeline lo reporta
  como `NotSingleDof{2}` / `rigid_foldability: Failed` — un patrón con
  cortes solo llega al visor si de verdad tiene trayectoria 1-GDL.
- El importador (`editor-core`) deduplica los dos labios a UN elemento de
  corte y reconstruye el lazo de borde por POSICIONES (la boca de una
  ranura duplica un vértice del borde). Round-trip doc→CP→doc→CP con test.
- Los labios coinciden geométricamente en el estado plano; en colisiones
  son contacto coplanar, el mismo caso que todo el papel plano.
- La ordenación canónica de vértices de `planar` se conserva para los
  originales; las copias de la cirugía se añaden al final en orden
  determinista (permutar la entrada da el mismo CP bit a bit — test).
