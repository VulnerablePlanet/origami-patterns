# ADR-0008 — IA avanzada: entrenamiento offline en Python, inferencia en Candle

- **Estado:** aceptada (Fase 9, 2026-07-23). Implementación PLANIFICADA (arranca
  tras el Hito A de la Fase 8).
- **Contexto:** la Fase 9 lleva la IA del proyecto del VAE-MLP actual (Fase 1) a
  arquitecturas de grafo y generativas: percepción imagen→árbol, GNN sobre el CP,
  RL multiobjetivo y difusión de grafos. El proyecto eligió Candle en la Fase 1.3
  EXACTAMENTE para no tener Python en el hot path, y ese principio no se toca. Pero
  Candle 0.9 no entrena RL ni difusión a escala, y el ecosistema de entrenamiento
  (autodiff maduro, PyG, TorchRL, GPU) vive en PyTorch. Hay que decidir dónde cae
  la frontera. Investigación de respaldo: `research/Priorización de frentes.md`.

## Decisiones

1. **Frontera entrenamiento/inferencia.** El ENTRENAMIENTO pesado (CNN de
   percepción, GNN, RL, difusión) se hace OFFLINE en Python (PyTorch + PyG +
   TorchRL o equivalente), fuera del repositorio de producción y del hot path. La
   INFERENCIA se hace en Candle 0.9 (CPU/`wasm32`, pesos en safetensors), como ya
   se hace con el VAE. Regla: arquitectura definida en PyTorch → pesos exportados a
   safetensors → réplica exacta en Candle → verificación con PRUEBAS DORADAS
   (igualdad de top-k, máscaras, decisiones discretas) ANTES del despliegue.
2. **El engine es la fuente de datos y el juez.** El motor Rust genera el dataset
   (árbol→CP determinista), etiqueta válido/inválido con CAUSA, y provee la
   recompensa vectorial (plegabilidad, colisión, simetría, eficiencia) y el
   `candidate_actions(state)` con action-masking del RL. La certificación final de
   cualquier salida generativa la da SIEMPRE el validador exacto — la IA propone,
   el engine dispone (principio 1).
3. **Prioridad por valor/esfuerzo:** P1 percepción imagen→árbol (el único eslabón
   donde la IA aporta de verdad, porque árbol→CP ya es determinista) → P2 GNN como
   heurístico que ORDENA el solver exacto → P3 búsqueda/RL (baselines MCTS/
   evolución antes que PPO/GFlowNet) → P4 difusión, CONDICIONAL a demostrar ventaja.
4. **Restricciones duras como máscaras, nunca como recompensa blanda.**
   Flat-foldability y colisión se codifican como límites/máscaras del espacio de
   acciones, no como términos suaves del reward — que se hackean. Cualquier
   reward-hacking observado obliga a actualizar los tests.
5. **Datos versionados por `engine_version`.** Las tolerancias geométricas cambian
   entre versiones del motor; las etiquetas viejas caducan. Cada muestra y traza se
   versiona, y los splits se separan por TOPOLOGÍA (hash) para evitar leakage.

## Justificación

- Preserva el principio de "sin Python en el hot path" donde importa (producción/
  inferencia) sin negarse la única vía práctica de entrenar RL/difusión (offline,
  GPU, PyTorch). La alternativa —entrenar todo en Candle CPU— no es viable para RL
  ni difusión y limitaría la fase a modelos triviales.
- La métrica que gobierna la percepción no es un F1 arbitrario sino
  **DownstreamSuccess@K** (≥1 de los top-K árboles produce un CP válido en el
  pipeline real): mide lo que de verdad importa, el éxito GEOMÉTRICO aguas abajo.
- Evita el error del VAE previo: 100% de validez con β=0.01 OCULTÓ colapso
  posterior. El gate de despliegue exige validez ALTA *y* diversidad suficiente,
  con monitoreo de KL activo y varianza condicional.

## Consecuencias

- Nace un stack de entrenamiento offline en Python (repo/carpeta separada, NO en
  el workspace Rust de producción) y un contrato de export a safetensors +
  pruebas doradas de equivalencia PyTorch↔Candle.
- `ai-service` (axum) gana endpoints de inferencia para los modelos nuevos; el
  cliente sigue RE-VALIDANDO localmente contra el engine (frontera de confianza
  intacta desde la Fase 2.8/3.5).
- Riesgos declarados: ambigüedad visual (top-K con incertidumbre, no un vector
  único), shortcut learning (negativos difíciles + tests OOD), coste del oráculo
  (caching por `state_hash`, validadores incrementales), y desajuste de precisión
  PyTorch↔Candle (pruebas doradas obligatorias). La difusión (P4) se DESCARTA sin
  vergüenza si no supera a GNN+RL.
