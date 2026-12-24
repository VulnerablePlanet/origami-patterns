# Barra con opciones, giro 3D sobre el papel y cierre por pantalla desconectada

Pedido el 2026-12-23, tras probar el chat integrado.

## 1. Giro del papel en 3D

«Como si el papel se moviera con un cubo y no el papel físico». Era literal. Causas, medidas:

| Causa | Efecto medido | Arreglo |
| --- | --- | --- |
| El pivote era el centro de la CAJA del papel al cargarlo; al plegar, el papel se va hacia su cara fija | arrastrar 200 px desplazaba 213 px el centro del papel en vez de girarlo | pivote = centro de masa del papel que se ve, tomado al pulsar |
| El arrastre lateral giraba siempre sobre la vertical del MUNDO | mirando por detrás, 60 px a la derecha llevaban lo de delante 91 px a la izquierda | giro libre sobre los ejes de la pantalla (cuaternión) |
| Se usaban las cuentas crudas del ratón | el papel no iba al paso del cursor | píxeles que recorre el cursor |
| Velocidad fija por píxel | igual para una figura grande o pequeña | cruzar la figura de lado a lado la gira media vuelta |
| Deslizar medía a la profundidad del pivote | el punto agarrado se escapaba | se mide a la profundidad del punto agarrado |
| Zoom y encuadre miraban el modelo rígido | con la física o la pista apuntaban a un papel que no se ve | usan la malla visible |

El test `the_model_follows_the_mouse_even_upside_down` daba por bueno el segundo fallo: seguía un
punto que en un caso quedaba delante y en el otro detrás. Se sustituye.

Precio del giro libre: el horizonte puede quedar inclinado. `F` sin nada elegido encuadra y endereza.

## 2. Opciones del panel a la barra

Pasan a la barra flotante, cada una con su icono y su ventanita: Montes y valles, Papel y vista,
Rejilla, Colores y marcas. En el panel quedan Selección (depende de lo elegido) y Capas (se
consulta mientras se dibuja). La ventanita no se cierra al trabajar en el lienzo.

## 3. Empezar de cero

Arriba del panel, con su nombre y en el color de lo que borra. Pregunta antes, dice cuántos trazos
se pierden, y el foco nace en «Cancelar». «Borrar todo» del árbol pregunta igual.

## 4. Cierre al desconectar una pantalla

Fallo de `winit` 0.30.13 en Windows. Copia parcheada de `bevy_winit`:
`third_party/bevy_winit/PATCH.md`. Se descartó copiar `winit` (57 000 líneas frente a 4 500) y pasar
a `winit` 0.31, que es beta y Bevy 0.18 no admite.
