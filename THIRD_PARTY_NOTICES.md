# Avisos de terceros

## Flat-Folder (Jason S. Ku)

El módulo `engine::flat_layers` es un PORT a Rust de [Flat-Folder](https://github.com/origamimagiro/flat-folder),
tomado del commit `d50004815fb738d009e5b87b2307fbaefa717ef0`. Cada archivo portado lleva
esta atribución en su cabecera. Las desviaciones deliberadas respecto del original (por
ejemplo, el pseudo-ángulo en lugar de `atan2`) están documentadas en la cabecera de cada
módulo. Los ejemplos de Flat-Folder (`examples/`) NO se incluyen en este repositorio.

```
MIT License

Copyright (c) 2022 Jason S. Ku (origamimagiro)

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## Phosphor Icons

Los iconos de la interfaz son la fuente [Phosphor Icons](https://github.com/phosphor-icons/web),
incluida a través de la crate `egui-phosphor`.

```
MIT License

Copyright (c) 2020-2021 Phosphor Icons

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## bevy_winit (Bevy)

`third_party/bevy_winit` es una copia de [bevy_winit](https://github.com/bevyengine/bevy) 0.18.1 con un
parche pequeño, descrito en `third_party/bevy_winit/PATCH.md`. Se distribuye bajo MIT o Apache-2.0;
los dos textos están en esa carpeta.
