# QA de la importación: normal y circular

Trece archivos propios para probar a mano que cada tipo de patrón entra y se pliega. Los escribe
una prueba, que además comprueba sola lo mismo que dice la tabla:

```text
KIT_QA=/ruta/a/una/carpeta cargo test -p formats --profile ci --test kit_qa_test -- --include-ignored
```

## Cómo se prueba cada uno

1. Suelta el archivo en la ventana, o *Importar…*.
2. Si sale «Este archivo no se puede abrir» con el botón **Reconstruir**, púlsalo: es lo esperado con
   las imágenes sin rejilla. El borrador aparece en la lista de proyectos, marcado «(reconstruido)».
3. Compara el dibujo con el archivo: mismas líneas y mismos colores.
4. **Simular en 3D** (`Enter`).

| Archivo | Qué prueba | Cómo entra | En 3D |
|---|---|---|---|
| `01-rejilla.png` | rejilla, líneas rectas y a 45° | directo | pliega plano |
| `02-angulos-22-5.png` | ángulos de 22,5° | Reconstruir | pliega plano |
| `03-valles-a-rayas.png` | el mismo, con los valles a rayas | Reconstruir | pliega plano |
| `04-rectangular.jpg` | papel rectangular, trazo fino y JPEG | Reconstruir | pliega plano |
| `05-papel-redondo.png` | papel redondo con pliegues rectos | Reconstruir | pliega plano |
| `06-anillos-y-radios.png` | parece hecho de círculos: 3 anillos y 16 radios | Reconstruir | **pliega plano** |
| `07-ovalos-concentricos.png` | óvalos curvos de verdad | Reconstruir | se simula, no queda plano |
| `08-circulo-y-radios.png` | un círculo curvo con radios | Reconstruir | se simula, no queda plano |
| `09-anillos-y-radios.cp` | el 06 en `.cp` | directo | **pliega plano** |
| `10-anillos-y-radios.fold` | el 06 en FOLD | directo | **pliega plano** |
| `11-curvas.svg` | papel redondo, dos círculos y radios | directo, con aviso de curvas | se simula, no queda plano |
| `12-curvas.pdf` | dos arcos de lado a lado | directo, con aviso de curvas | se simula, no queda plano |
| `13-angulos-22-5.svg` | el 02 en SVG | directo | pliega plano |

## Qué no es un fallo

- Un pliegue **curvo** no queda plano nunca, en papel tampoco. Un óvalo cerrado en una hoja entera
  apenas se levanta.
- Con curvas, el 3D sale con el aviso «Plegado con curvas»: cierra los pliegues sin estirar el papel
  hasta que se toca consigo mismo. En el 11 son unos 92°; en el 12, unos 148°.
- «El papel tiene 13 grados de libertad» en el 09 y el 10: avisa de que hay varias formas de llegar;
  se pliega entero, en 11 etapas.
- Un **anillo de tramos rectos** con un vértice en cada radio sí pliega plano, aunque de lejos parezca
  un círculo. Es la diferencia entre el 06 y el 08.
- Lo reconstruido puede tener errores con dibujos pequeños, a rayas o con muchos radios. Los límites
  medidos están en [`plan-importar-imagen.md`](plan-importar-imagen.md).
