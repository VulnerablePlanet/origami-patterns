# ADR-0021 — El 3D de los pliegues curvos: el papel se curva, no se estira

- **Estado:** aceptada (2026-12-31). Completa el [ADR-0012](0012-figura-final-calculada-vs-simulada.md).
- **Contexto:** un pliegue curvo no llega nunca a plano, así que no hay figura final a la que llevar el
  papel. Hasta ahora esos patrones caían en la física de siempre, que dobla caras rígidas y, para
  cerrar una curva, tiene que estirarlas: en un dibujo del kit de pruebas llegaba a un 36 %.

## Por qué no hace falta estirarlo

Estirar es que la distancia entre dos puntos, medida sobre el papel, cambie. El papel de verdad casi no
se deja: se arruga o se rompe. Curvarse, en cambio, no cuesta nada, y es lo que hacen las dos caras de un
pliegue curvo. Las caras rígidas no saben curvarse; una malla fina, sí.

## Decisión

1. **Motor aparte** (`engine::curved_fold`). La hoja es una malla de unos 1000 nodos que sigue los
   pliegues. Estirar un triángulo cuesta muchísimo, doblarlo poco, y cada pliegue tira hacia su ángulo.
   La postura es la que menos cuesta (Gauss-Newton amortiguado con factorización dispersa).
2. **Se cierran todos los pliegues a la vez**, paso a paso, y se para cuando el papel se toca consigo
   mismo, cuando habría que estirarlo o cuando ya no cierra más. Ahí está el 100 % de la barra, y el panel
   dice el ángulo y el motivo.
3. **Solo con curvas de verdad y sin errores del dibujo** (`FigureVerdict::Curved`). Donde una curva acaba
   en otro pliegue, como en el aro de un cuenco, o hace un pico, los ángulos no cierran en plano y no
   tienen por qué: pasa en casi todos los patrones curvos publicados. Un nudo
   que no toca ninguna curva, un quiebro que cambia de monte a valle, los colores cambiados o una cara
   rota sí son errores, y se señalan como siempre.
4. **Sin modos de capas:** no hay figura plana cuyas capas contar.

## Límites

- El papel no tiene grosor al tocarse: se para justo antes de atravesarse, no se apoya y sigue.
- Los pliegues se cierran a la vez. Si en papel hay que cerrar unos antes que otros para llegar más lejos,
  aquí no se ve.
- El ángulo final depende algo de la malla: unos grados arriba o abajo.

## Alternativas descartadas

- **Afinar la física de siempre.** Sus caras son rígidas: el estirado no es un error de cálculo, es lo
  único que puede ceder.
- **Construir la forma exacta con reglas de la curva.** Vale para un pliegue suelto; con varias curvas y
  radios que se cruzan no hay fórmula.
