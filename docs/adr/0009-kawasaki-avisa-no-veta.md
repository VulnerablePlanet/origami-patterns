# ADR-0009: Kawasaki avisa, no veta

## Estado
Aceptado (2026-08-20). Amplía el [ADR-0001](0001-maekawa-scope.md), que se
queda corto en su última afirmación.

## Contexto
El ADR-0001 degradó Maekawa a `Warning` con un argumento exacto: es condición
necesaria de plegado PLANO, y este proyecto pide plegado RÍGIDO, cuyo estado
objetivo no es plano. Y cerró diciendo que Kawasaki se mantiene SIEMPRE como
fallo duro.

Ese cierre no se sostiene, porque Kawasaki es exactamente la misma clase de
condición: la suma alternada de sectores vale 180° si y solo si el vértice
puede APLANARSE. No dice nada sobre si el papel se dobla.

El síntoma llegó del editor. Dibujar dos pliegues que forman un ángulo y se
encuentran en un vértice interior devolvía «Kawasaki violado» y no dejaba
plegar. La objeción del usuario —que el origami complejo viola Kawasaki
constantemente— es correcta.

Contraejemplo medido, un vértice de grado 4 al que se le desvía un rayo:

```text
  desvío   Kawasaki   rígido         física: fuera_plano / deformación
       0   cumple     PLIEGA dof=1   1.052 / 0.01 %
       5   VIOLA      PLIEGA dof=1   1.330 / 0.00 %
      15   VIOLA      PLIEGA dof=1   1.404 / 0.00 %
      30   VIOLA      PLIEGA dof=1   1.411 / 0.00 %
```

La deformación BAJA al violar Kawasaki. El veto no protegía de nada.

Segundo contraejemplo, esta vez de dentro de la casa: el helper `broken_miura`
de `client/src/candidates.rs` fabricaba un CP «matemáticamente inválido»
desplazando un vértice del Miura 3×3 (0.3, 0.2). Ese CP pliega rígido con 1
GDL. El proyecto llevaba tiempo llamando inválido a un patrón válido.

## Decisión
Kawasaki pasa a comportarse igual que Maekawa y que la plano-plegabilidad
local, gobernado por el mismo `ValidationConfig.strict_flat_foldability`:

- `false` (default): violación → `Warning`. No corta el pipeline ni invalida.
- `true`: fallo duro, para pipelines que exijan plegado plano.

`is_valid` pasa a exigir `Passed` solo en rigid-foldability y colisiones. Las
TRES condiciones de aplanado admiten `Passed` o `Warning`.

En el cliente caen los dos vetos que quedaban: el de «Simular en 3D» (que
además impedía caer al plegado por física) y el de «Simular física» —este
último era la contradicción más gorda del editor: rechazaba el dibujo por no
aplanar justo antes de entrar al único camino que nunca prometió aplanarlo—.

`ValidationReport` gana `rigid_dof: Option<usize>` para que el rechazo pueda
nombrar la causa REAL. No es la misma en los dos extremos: `Some(0)` es papel
RÍGIDO (un vértice interior de grado 2 en ángulo, o de grado 3, no gira: hacen
falta 4 rayos) y `Some(n>1)` es un mecanismo con una FAMILIA de formas plegadas.
El cliente decía «una malla densa tiene varios GDL» en los dos casos, que en el
caso frecuente del editor afirmaba justo lo contrario de lo que pasaba.

## Consecuencias
- El dibujo del usuario ya no se rechaza por Kawasaki. Sigue sin plegarse
  rígido —tiene 0 GDL de verdad, y eso es física, no convención— pero cae al
  simulador y el mensaje explica qué le falta al dibujo y cómo arreglarlo.
- El aviso de deformación (`DISTORTION_WARNING`, Fase 8.9) se vuelve la última
  línea de honestidad: si la forma que sale del simulador estira el papel, se
  dice con el número delante.
- Los marcadores rojos del lienzo no cambian: ya documentaban que señalan
  «no aplana», no «no pliega».
- Lo que NO se relaja: colisiones (papel atravesando papel) y plegabilidad
  rígida siguen siendo fallo duro para `is_valid`.
