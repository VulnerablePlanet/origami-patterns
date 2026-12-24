// La pantalla de carga: Trunk llama a estas funciones mientras baja la aplicación
// (`data-initializer` en `index.html`). La quita la propia aplicación al pintar.

const byId = (id) => document.getElementById(id);

function fail(text) {
  byId("cargando-barra")?.remove();
  const label = byId("cargando-texto");
  if (label) label.textContent = text;
}

function hasWebGl2() {
  try {
    return !!document.createElement("canvas").getContext("webgl2");
  } catch {
    return false;
  }
}

const megabytes = (bytes) => (bytes / 1e6).toFixed(0);

export default function loading() {
  let blocked = false;
  return {
    onStart: () => {
      if (hasWebGl2()) return;
      blocked = true;
      fail(
        "Este navegador no puede mostrar gráficos 3D (WebGL 2). Actualízalo, activa la " +
          "aceleración gráfica o prueba con otro.",
      );
      // Sin gráficos no hay nada que abrir: se corta aquí y no se baja la aplicación entera.
      throw new Error("sin WebGL 2");
    },
    onProgress: ({ current, total }) => {
      const label = byId("cargando-texto");
      const bar = byId("cargando-barra");
      if (!label || !bar) return;
      if (total > 0 && current >= total) {
        bar.removeAttribute("value");
        label.textContent = "Abriendo el editor…";
      } else if (total > 0) {
        bar.max = total;
        bar.value = current;
        label.textContent = `Cargando: ${megabytes(current)} de ${megabytes(total)} MB`;
      } else {
        label.textContent = `Cargando: ${megabytes(current)} MB`;
      }
    },
    onFailure: (error) => {
      console.error(error);
      if (!blocked) {
        fail("No se pudo abrir el editor. Comprueba tu conexión y recarga la página.");
      }
    },
  };
}
