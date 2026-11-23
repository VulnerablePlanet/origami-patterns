// Oraculo de variables y restricciones (cambio estado-plano-con-capas, lote F1-B).
//
// Ejecuta el JS de Flat-Folder (https://github.com/origamimagiro/flat-folder, commit
// d50004815fb738d009e5b87b2307fbaefa717ef0, MIT, (c) 2022 Jason S. Ku) y escribe un TSV
//   nombre \t variables \t taco-taco \t taco-tortilla \t tortilla-tortilla \t transitividad \t reducida
// (transitividad = all/3, reducida = reduced/3, como el CSV publicado) que los tests
// (formats/tests/flat_layers_oracle_test.rs) comparan con el port a Rust.
//
// Este script NO copia codigo de Flat-Folder: lo IMPORTA de un clon local. Los ejemplos
// tampoco estan en el repositorio.
//
// Uso:  node ff_constraints_dump.mjs <clon-de-flat-folder> <salida.tsv> [carpeta-de-.fold] [max-caras]
//   sin carpeta: los ejemplos de <clon>/examples/{instagram,grids} (nombre `conjunto/archivo`);
//   max-caras (defecto 120): se saltan los archivos con mas caras (la transitividad crece O(F^3)).
import fs from "fs";
import path from "path";
import { pathToFileURL } from "url";

const [ff, out, folder, maxFacesArg] = process.argv.slice(2);
if (!ff || !out) {
  console.error("uso: node ff_constraints_dump.mjs <clon> <salida.tsv> [carpeta] [max-caras]");
  process.exit(1);
}
const maxFaces = maxFacesArg ? Number(maxFacesArg) : 120;
const imp = (f) => import(pathToFileURL(path.join(ff, "src", f)).href);
const { X } = await imp("conversion.js");
const { M } = await imp("math.js");

function measure(j) {
  const V = j.vertices_coords, EV = j.edges_vertices, EA = j.edges_assignment, FV = j.faces_vertices;
  if (FV.length > maxFaces) return "SKIP";
  const [EF] = X.EV_FV_2_EF_FE(EV, FV);
  const [Vf] = X.V_FV_EV_EA_2_Vf_Ff(V, FV, EV, EA);
  const L = EV.map((P) => M.expand(P, Vf));
  const [P, SP, SE] = X.L_2_V_EV_EL(L);
  if (P.length == 0) return "ERR";
  const [, CP] = X.V_EV_2_VV_FV(P, SP);
  const [SC] = X.EV_FV_2_EF_FE(SP, CP);
  const [CF, FC] = X.EF_FV_P_SP_SE_CP_SC_2_CF_FC(EF, FV, P, SP, SE, CP, SC);
  const BF = X.EF_SP_SE_CP_CF_2_BF(EF, SP, SE, CP, CF);
  const BI = new Map();
  for (const [i, F] of BF.entries()) BI.set(F, i);
  const BT = X.BF_BI_EF_SE_CF_SC_2_BT(BF, BI, EF, SE, CF, SC);
  const n = [0, 0, 0];
  for (const bT of BT) for (let i = 0; i < 3; ++i) n[i] += bT[i].length;
  for (const [i, d] of [[0, 6], [1, 2], [2, 2]]) n[i] /= d;
  const CC = X.FC_BF_BI_BT_2_CC(FC, BF, BI, BT);
  const tc = { all: 0, reduced: 0 };
  for (const k of BF) {
    const [f1, f2] = M.decode(k);
    X.FC_CF_CC_Bf_2_Bt3(FC, CF, CC, [f1, f2], tc);
  }
  return [BF.length, n[0], n[1], n[2], tc.all / 3, tc.reduced / 3].join("\t");
}

const jobs = [];
if (folder) {
  for (const f of fs.readdirSync(folder).sort())
    if (f.endsWith(".fold")) jobs.push([f.replace(/\.fold$/, ""), path.join(folder, f)]);
} else {
  for (const set of ["instagram", "grids"]) {
    const dir = path.join(ff, "examples", set);
    for (const f of fs.readdirSync(dir).sort())
      if (f.endsWith(".fold")) jobs.push([`${set}/${f}`, path.join(dir, f)]);
  }
}
const lines = [];
for (const [name, file] of jobs) {
  try {
    const r = measure(JSON.parse(fs.readFileSync(file, "utf8")));
    if (r !== "SKIP") lines.push(`${name}\t${r}`);
  } catch (e) {
    console.error(`${name}: ${e.message}`);
    lines.push(`${name}\tERR`);
  }
}
fs.writeFileSync(out, lines.join("\n") + "\n");
console.log(`${lines.length} ejemplos -> ${out}`);
