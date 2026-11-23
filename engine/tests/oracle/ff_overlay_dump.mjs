// Oraculo del grafo de solapamiento (cambio estado-plano-con-capas, lote F1-A).
//
// Ejecuta el JS de Flat-Folder (https://github.com/origamimagiro/flat-folder, commit
// d50004815fb738d009e5b87b2307fbaefa717ef0, MIT, (c) 2022 Jason S. Ku) sobre sus ejemplos
// y escribe un TSV `conjunto/archivo \t eps_i \t puntos \t segmentos \t celdas` que el
// test `flat_layers_csv_oracle` (formats/tests) compara con el port a Rust.
//
// Este script NO copia codigo de Flat-Folder: lo IMPORTA de un clon local. Los ejemplos
// tampoco estan en el repositorio.
//
// Uso:  node ff_overlay_dump.mjs <clon-de-flat-folder> <salida.tsv>
//       (los ejemplos se leen de <clon>/examples/{instagram,grids})
import fs from "fs";
import path from "path";
import { pathToFileURL } from "url";

const [ff, out] = process.argv.slice(2);
if (!ff || !out) {
  console.error("uso: node ff_overlay_dump.mjs <clon-de-flat-folder> <salida.tsv>");
  process.exit(1);
}
const { X } = await import(pathToFileURL(path.join(ff, "src/conversion.js")).href);
const { M } = await import(pathToFileURL(path.join(ff, "src/math.js")).href);
const lines = [];
for (const set of ["instagram", "grids"]) {
  const dir = path.join(ff, "examples", set);
  for (const f of fs.readdirSync(dir).sort()) {
    if (!f.endsWith(".fold")) continue;
    const j = JSON.parse(fs.readFileSync(path.join(dir, f), "utf8"));
    const V = j.vertices_coords, EV = j.edges_vertices, EA = j.edges_assignment, FV = j.faces_vertices;
    try {
      const [Vf] = X.V_FV_EV_EA_2_Vf_Ff(V, FV, EV, EA);
      const L = EV.map((P) => M.expand(P, Vf));
      const [P, SP, , eps_i] = X.L_2_V_EV_EL(L);
      if (P.length == 0) { lines.push(`${set}/${f}\tERR`); continue; }
      const [, CP] = X.V_EV_2_VV_FV(P, SP);
      lines.push(`${set}/${f}\t${eps_i}\t${P.length}\t${SP.length}\t${CP.length}`);
    } catch (e) {
      lines.push(`${set}/${f}\tERR ${e.message}`);
    }
  }
}
fs.writeFileSync(out, lines.join("\n") + "\n");
console.log(`${lines.length} ejemplos -> ${out}`);
