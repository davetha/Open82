FROM rust:1.97-bookworm

RUN apt-get update && apt-get install -y --no-install-recommends \
    clang \
    lld \
    pkg-config \
    libasound2-dev \
    libudev-dev \
    libwayland-dev \
    libxkbcommon-dev \
    libvulkan-dev \
    curl \
    ca-certificates \
    && rm -rf /var/lib/apt/lists/*

RUN rustup target add wasm32-unknown-unknown

ARG WASM_BINDGEN_VERSION=0.2.131
RUN curl -fsSL "https://github.com/wasm-bindgen/wasm-bindgen/releases/download/${WASM_BINDGEN_VERSION}/wasm-bindgen-${WASM_BINDGEN_VERSION}-x86_64-unknown-linux-musl.tar.gz" \
    | tar -xz --strip-components=1 -C /usr/local/bin --wildcards '*/wasm-bindgen' \
    && chmod +x /usr/local/bin/wasm-bindgen \
    && wasm-bindgen --version

WORKDIR /workspace
