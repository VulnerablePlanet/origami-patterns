// Oraculo de la preparacion del solver (cambio estado-plano-con-capas, lote F1-C).
//
// Ejecuta el JS de Flat-Folder (https://github.com/origamimagiro/flat-folder, commit
// d50004815fb738d009e5b87b2307fbaefa717ef0, MIT, (c) 2022 Jason S. Ku): construye el grafo,
// las variables y las restricciones, y corre `initial_assignment` y `get_components` (la
// parte de `process_file` anterior a `solve`). Escribe un TSV que
// `formats/tests/flat_layers_oracle_test.rs` compara con el port a Rust:
//   nombre \t OK \t variables \t taco-taco \t taco-tortilla \t tortilla-tortilla \t
//          transitividad \t reducida \t componentes \t asignadas \t |tamano|tamano|...
//   nombre \t UNSAT \t tipo \t caras-de-la-restriccion \t caras-en-conflicto
//   nombre \t ERR
// (transitividad = all/3 y reducida = reduced/3 tras initial_assignment + get_components,
// como el CSV publicado; componentes = GB.length, incluida la 0 de lo asignado).
//
// Este script NO copia codigo de Flat-Folder: lo IMPORTA de un clon local. Los ejemplos
// tampoco estan en el repositorio.
//
// Uso:  node ff_prepare_dump.mjs <clon-de-flat-folder> <salida.tsv> [max-caras] [conjuntos]
//   conjuntos: lista separada por comas de subcarpetas de <clon>/examples o de rutas a carpetas
//              (defecto instagram,grids,unsatisfiable)
//   max-caras (defecto 120): se saltan los archivos con mas caras.
import fs from "fs";
import path from "path";
import { pathToFileURL } from "url";

const [ff, out, maxFacesArg, setsArg] = process.argv.slice(2);
if (!ff || !out) {
  console.error("uso: node ff_prepare_dump.mjs <clon> <salida.tsv> [max-caras] [conjuntos]");
  process.exit(1);
}
const maxFaces = maxFacesArg ? Number(maxFacesArg) : 120;
const sets = (setsArg || "instagram,grids,unsatisfiable").split(",");
const imp = (f) => import(pathToFileURL(path.join(ff, "src", f)).href);
const { X } = await imp("conversion.js");
const { M } = await imp("math.js");
const { CON } = await imp("constraints.js");
const { SOLVER } = await imp("solver.js");
const { NOTE } = await imp("note.js");
NOTE.show = false;
CON.build();

function measure(j) {
  const V = j.vertices_coords, EV = j.edges_vertices, EA = j.edges_assignment, FV = j.faces_vertices;
  if (FV.length > maxFaces) return "SKIP";
  const [EF] = X.EV_FV_2_EF_FE(EV, FV);
  const [Vf, Ff] = X.V_FV_EV_EA_2_Vf_Ff(V, FV, EV, EA);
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
  const BA0 = SOLVER.EF_EA_Ff_BF_BI_2_BA0(EF, EA, Ff, BF, BI);
  const tc = { all: 0, reduced: 0 };
  const res = SOLVER.initial_assignment(BA0, BF, BT, BI, FC, CF, CC, tc);
  if (res.length == 3 && res[0].length == undefined) {
    const [type, F, E] = res;
    return ["UNSAT", CON.names[type], F.join(","), E.join(",")].join("\t");
  }
  const BA = res;
  const GB = SOLVER.get_components(BI, BF, BT, BA, FC, CF, CC, tc);
  const assigned = BA.filter((a) => a != 0).length;
  return ["OK", BF.length, n[0], n[1], n[2], tc.all / 3, tc.reduced / 3, GB.length, assigned,
    "|" + GB.map((g) => g.length).join("|") + "|"].join("\t");
}

const lines = [];
for (const set of sets) {
  const dir = fs.existsSync(set) ? set : path.join(ff, "examples", set);
  if (!fs.existsSync(dir)) continue;
  for (const f of fs.readdirSync(dir).sort()) {
    if (!f.endsWith(".fold")) continue;
    const name = fs.existsSync(set) ? f : `${set}/${f}`;
    try {
      const r = measure(JSON.parse(fs.readFileSync(path.join(dir, f), "utf8")));
      if (r !== "SKIP") lines.push(`${name}\t${r}`);
    } catch (e) {
      console.error(`${name}: ${e.message}`);
      lines.push(`${name}\tERR`);
    }
  }
}
fs.writeFileSync(out, lines.join("\n") + "\n");
console.log(`${lines.length} ejemplos -> ${out}`);
