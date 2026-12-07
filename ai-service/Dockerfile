# Imagen de despliegue del `ai-service` (endpoint HTTP de inferencia del VAE).
#
# El contexto de build es la RAÍZ del repo, no `ai-service/`: este crate
# depende de `persistence` por path (`persistence = { path = "../persistence" }`),
# así que Cargo necesita ver el workspace entero. Construir con:
#
#   docker build -f ai-service/Dockerfile -t origami-ai .
#
# ...o dejar que lo haga `docker compose --profile ai up --build`.

# ---------------------------------------------------------------------------
# Etapa 1 — compilación
# ---------------------------------------------------------------------------
# Versión FIJADA, y debe coincidir con el `channel` de `rust-toolchain.toml` y
# con el `rust-toolchain.toml` que instala `.github/workflows/ci.yml`. Si divergen, la imagen puede compilar
# con un compilador distinto al que valida el CI — que es exactamente el
# problema que `rust-toolchain.toml` vino a resolver.
FROM rust:1.97.1 AS builder

WORKDIR /src
COPY . .

# Solo el binario `serve`. El crate declara además `train` y `sample`, que son
# herramientas OFFLINE (entrenamiento y muestreo): no pintan nada en una imagen
# de servicio y compilarlas alargaría el build sin motivo.
RUN cargo build --release -p ai-service --bin serve

# ---------------------------------------------------------------------------
# Etapa 2 — runtime
# ---------------------------------------------------------------------------
# `slim` en vez de la imagen de Rust completa: la etapa de build pesa varios GB
# (toolchain + registry + target/) y nada de eso hace falta para ejecutar.
#
# Candle va en CPU, sin features de CUDA/Metal (ver ai-service/Cargo.toml), así
# que no hay runtime de GPU que instalar. Y el árbol de dependencias no incluye
# openssl-sys ni native-tls — la pila TLS es `rustls`, Rust puro — así que
# basta con `ca-certificates` para los certificados raíz.
FROM debian:bookworm-slim

RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/*

# Usuario sin privilegios: el servicio solo lee un checkpoint montado en
# solo-lectura y habla con Postgres. No necesita root, y no dárselo limita el
# daño si el endpoint resultara explotable.
RUN useradd --system --create-home --uid 10001 origami
USER origami

COPY --from=builder /src/target/release/serve /usr/local/bin/serve

# El endpoint es untrusted POR DISEÑO: el cliente SIEMPRE re-valida los
# candidatos contra `engine` antes de usarlos (ver README). Esta imagen no
# cambia ese contrato.
EXPOSE 8080

# `--checkpoint` es obligatorio y NO tiene default, así que hay que pasarlo al
# ejecutar; el checkpoint se monta como volumen, nunca se hornea (es un
# artefacto entrenado, no versionado). Recuerda `--host 0.0.0.0`: el default
# 127.0.0.1 dentro de un contenedor lo deja inalcanzable desde fuera.
#
#   docker run --rm -p 8080:8080 -v "$PWD/checkpoints:/checkpoints:ro" \
#     origami-ai --checkpoint /checkpoints --host 0.0.0.0
ENTRYPOINT ["serve"]
