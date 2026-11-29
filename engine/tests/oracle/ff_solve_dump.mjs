// Oraculo de la busqueda y del estado (cambio estado-plano-con-capas, lote F1-D).
//
// Ejecuta el JS de Flat-Folder (https://github.com/origamimagiro/flat-folder, commit
// d50004815fb738d009e5b87b2307fbaefa717ef0, MIT, (c) 2022 Jason S. Ku): `process_file` hasta
// `solve` y el estado (`BF_GB_GA_GI_2_edges` + `CF_edges_2_CD`) de la PRIMERA solucion de
// cada componente. Escribe un TSV que `formats/tests/flat_layers_oracle_test.rs` compara con
// el port a Rust:
//   nombre \t OK \t |n0|n1|...| \t huella-del-estado
//   nombre \t UNSAT                      (la asignacion inicial ya es insatisfacible)
//   nombre \t UNSATC \t componente       (una componente sin solucion)
//   nombre \t ERR
// n_i = soluciones halladas en la componente i (maximo `lim`; la 0 es lo asignado: 1).
// La huella es FNV-1a de 32 bits sobre las pilas por celda (de abajo a arriba), con las celdas
// ORDENADAS como listas: no depende de la numeracion de las celdas (el desarrollo plano del
// port difiere del de Flat-Folder en una isometria).
//
// Este script NO copia codigo de Flat-Folder: lo IMPORTA de un clon local. Los ejemplos
// tampoco estan en el repositorio.
//
// Uso:  node ff_solve_dump.mjs <clon-de-flat-folder> <salida.tsv> [max-caras] [lim] [conjuntos]
//   conjuntos: lista separada por comas de subcarpetas de <clon>/examples o de rutas a carpetas
//              (defecto instagram,grids)
//   max-caras (defecto 120): se saltan los archivos con mas caras.
//   lim (defecto 20): estados como maximo por componente.
import fs from "fs";
import path from "path";
import { pathToFileURL } from "url";

const [ff, out, maxFacesArg, limArg, setsArg] = process.argv.slice(2);
if (!ff || !out) {
  console.error("uso: node ff_solve_dump.mjs <clon> <salida.tsv> [max-caras] [lim] [conjuntos]");
  process.exit(1);
}
const maxFaces = maxFacesArg ? Number(maxFacesArg) : 120;
const lim = limArg ? Number(limArg) : 20;
const sets = (setsArg || "instagram,grids").split(",");
const imp = (f) => import(pathToFileURL(path.join(ff, "src", f)).href);
const { X } = await imp("conversion.js");
const { M } = await imp("math.js");
const { CON } = await imp("constraints.js");
const { SOLVER } = await imp("solver.js");
const { NOTE } = await imp("note.js");
NOTE.show = false;
CON.build();

function fnv(h, x) {
  return Math.imul((h ^ (x & 0xffffffff)) >>> 0, 16777619) >>> 0;
}

function digest(CD) {
  const cells = CD.map((S) => Array.from(S));
  cells.sort((a, b) => {
    for (let i = 0; i < Math.min(a.length, b.length); ++i) {
      if (a[i] != b[i]) return a[i] - b[i];
    }
    return a.length - b.length;
  });
  let h = 2166136261;
  for (const S of cells) {
    h = fnv(h, S.length + 0x10000);
    for (const f of S) h = fnv(h, f + 1);
  }
  return h.toString(16).padStart(8, "0");
}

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
  const CC = X.FC_BF_BI_BT_2_CC(FC, BF, BI, BT);
  const BA0 = SOLVER.EF_EA_Ff_BF_BI_2_BA0(EF, EA, Ff, BF, BI);
  const tc = { all: 0, reduced: 0 };
  const res = SOLVER.initial_assignment(BA0, BF, BT, BI, FC, CF, CC, tc);
  if (res.length == 3 && res[0].length == undefined) return "UNSAT";
  const BA = res;
  const GB = SOLVER.get_components(BI, BF, BT, BA, FC, CF, CC, tc);
  const GA = SOLVER.solve(BI, BF, BT, BA, GB, FC, CF, CC, lim);
  if (GA.length == undefined) return `UNSATC\t${GA}`;
  const edges = X.BF_GB_GA_GI_2_edges(BF, GB, GA, GB.map(() => 0));
  const CD = X.CF_edges_2_CD(CF, edges);
  return ["OK", "|" + GA.map((A) => A.length).join("|") + "|", digest(CD)].join("\t");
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
