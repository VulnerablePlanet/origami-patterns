# mv-auto-assignment Specification

## Purpose

Asignar montaña/valle a un patrón cuando existe una asignación localmente plegable, o declarar `Infeasible`; nunca inventar una. Certifica la condición LOCAL por vértice interior (Kawasaki, Maekawa, Big-Little-Big, crimp), no el orden global de capas.

## Requirements

### Requirement: asignación local o resultado honesto

El asignador MUST devolver una de tres cosas distinguibles: `Assigned` (una asignación por tramo, posicional con `cp.creases`), `Infeasible` (probado sin solución) o `BudgetExhausted` (presupuesto de conflictos agotado; se cuenta en conflictos y no en tiempo porque el motor no tiene reloj en wasm). Las tablas por vértice MUST usar las mismas tolerancias y el mismo oráculo `flat_fold` que el validador, de modo que toda asignación devuelta pase `local_flat_foldability_check`.

#### Scenario: Hu Tao se asigna completo
- GIVEN el CP de Hu Tao con un vértice de 4 valles
- WHEN se pide la asignación
- THEN el resultado MUST ser `Assigned` con 1432/1432 tramos plegables y el vértice de 4 valles reasignado
- AND el validador MUST aceptar el resultado sin avisos locales

#### Scenario: el dragón es Infeasible
- GIVEN el dragón de Lang (286 vértices, mínimo medido 34 imposibles)
- WHEN se pide la asignación
- THEN el resultado MUST ser `Infeasible` y MUST NOT devolver ninguna asignación inventada

#### Scenario: tope alcanzado no es «sin solución»
- GIVEN un patrón y un tope de conflictos que se agota antes de decidir
- WHEN se pide la asignación
- THEN el resultado MUST ser `BudgetExhausted`, distinto de `Infeasible`, y la llamada MUST terminar sin colgar

### Requirement: patrón ya correcto no cambia

Si la asignación existente ya es localmente plegable, el asignador MUST NOT modificar ningún tramo.

#### Scenario: Bookman queda intacto
- GIVEN Bookman, GenericMan16 o un `fold/*.fold` con asignación válida
- WHEN se pide la asignación automática
- THEN MUST NOT haber ningún cambio de asignación y los resultados de regresión MUST ser idénticos a los actuales

### Requirement: aplicar como UNA acción con deshacer

Aplicar una asignación `Assigned` al documento MUST ser una sola acción deshacible que mapee tramos planares a elementos del documento. Antes de aplicar, la asignación MUST poder verse en solo lectura. Un resultado `Infeasible` o `BudgetExhausted` MUST NOT modificar el documento.

#### Scenario: Ctrl+Z restaura exactamente
- GIVEN un documento sobre el que se aplicó una asignación
- WHEN el usuario deshace una vez
- THEN el documento MUST quedar exactamente igual (asignaciones y estructura) que antes de aplicar

#### Scenario: Infeasible no toca el documento
- GIVEN el dragón
- WHEN el usuario ejecuta «asignar automáticamente»
- THEN el documento MUST permanecer sin cambios y la pila de deshacer MUST no crecer

### Requirement: ejecución acotada y compatible con la web

El solver SAT (BatSat) MUST vivir en `engine`, compilar con `cargo check --target wasm32-unknown-unknown -p client` y respetar un tope de tiempo/conflictos; la interfaz MUST mostrar un estado «calculando». Si el spike falla, MAY sustituirse por backtracking propio sin cambiar este contrato.

#### Scenario: spike wasm
- GIVEN `engine` con la dependencia SAT
- WHEN se ejecuta `cargo check --target wasm32-unknown-unknown -p client`
- THEN MUST terminar sin errores

## Límites explícitos

- Los vértices de BORDE no se modelan: el defecto de borde de Hu Tao (TacoTortilla) MUST quedar fuera y NO se promete detectarlo.
- No hay confirmación global de capas (`MAX_FACES_EXACT = 10` se mantiene).
