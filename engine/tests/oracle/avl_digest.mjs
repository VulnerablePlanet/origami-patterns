// Resumen FNV-1a de una secuencia determinista de operaciones sobre el AVL de Flat-Folder
// (https://github.com/origamimagiro/flat-folder, commit d50004815fb738d009e5b87b2307fbaefa717ef0,
// MIT, (c) 2022 Jason S. Ku) con un comparador incoherente. Lo IMPORTA de un clon local; no
// copia su codigo. El test `el_avl_es_fiel_al_de_flat_folder_...` (engine/tests) reproduce la
// misma secuencia en Rust y exige el mismo resumen.
//
// Uso:  node avl_digest.mjs <clon-de-flat-folder>
import path from "path";
import { pathToFileURL } from "url";
const ff = process.argv[2];
if (!ff) { console.error("uso: node avl_digest.mjs <clon-de-flat-folder>"); process.exit(1); }
const { AVL } = await import(pathToFileURL(path.join(ff, "src/avl.js")).href);
const EPS = 0.7;
const comp = (x, e) => (Math.abs(x - e) / 10 < EPS ? 0 : (x < e ? -1 : 1));
let st = 12345 >>> 0;
const next = () => { st = (Math.imul(st, 1664525) + 1013904223) >>> 0; return st; };
const T = new AVL(comp);
let h = 0xcbf29ce484222325n;
const P = 0x100000001b3n, M64 = (1n << 64n) - 1n;
const feed = (v) => { h = ((h ^ BigInt(v === undefined ? 0 : v + 1)) * P) & M64; };
const counts = [0, 0, 0, 0, 0, 0];
for (let step = 0; step < 6000; step++) {
  const r = next();
  const x = (r >>> 8) % 1000;
  const op = (r >>> 4) % 6;
  counts[op]++;
  let res;
  if (op == 0 || op == 1) res = T.insert(x);
  else if (op == 2) res = T.next(x);
  else if (op == 3) res = T.prev(x);
  else if (op == 4) res = T.remove_next(x);
  else res = (step % 2 == 0) ? T.remove(x) : T.remove_prev(x);
  feed(res);
}
const inorder = T.iter();
for (const v of inorder) feed(v);
console.log(JSON.stringify({ len: T.length, digest: h.toString(), first: inorder.slice(0, 8), counts, check: T.check() }));
