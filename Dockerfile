# syntax=docker/dockerfile:1.7

ARG RUSTC_VERSION=stable

FROM clux/muslrust:${RUSTC_VERSION} AS toolchain

WORKDIR /source/september

FROM toolchain AS unversioned-manifests

COPY Cargo.toml Cargo.lock ./

RUN sed -i '0,/^version = .*/s//version = "0.0.0"/' Cargo.toml \
  && sed -i '/^name = "september"$/{n;s/^version = .*/version = "0.0.0"/}' Cargo.lock

FROM toolchain AS git-sha

RUN --mount=type=bind,target=/context \
  git -C /context rev-parse HEAD > /git-sha 2>/dev/null || echo UNKNOWN > /git-sha

FROM toolchain AS build

COPY --from=unversioned-manifests /source/september/ ./

RUN mkdir src && echo 'fn main() {}' > src/main.rs

# Cargo's package lock lives outside the mounted registry, so BuildKit must
# serialise access; a registry per platform keeps multi-arch builds parallel.
ARG TARGETARCH

RUN --mount=type=cache,id=cargo-registry-${TARGETARCH},target=/opt/cargo/registry,sharing=locked \
  cargo build --release --locked

COPY Cargo.toml Cargo.lock build.rs default.css ./
COPY src ./src

RUN --mount=type=bind,from=git-sha,source=/git-sha,target=/git-sha \
  --mount=type=cache,id=cargo-registry-${TARGETARCH},target=/opt/cargo/registry,sharing=locked \
  GIT_SHA="$(cat /git-sha)" cargo build --release --locked --bin september \
  && strip -s "target/${CARGO_BUILD_TARGET}/release/september" \
  && cp "target/${CARGO_BUILD_TARGET}/release/september" ./september

FROM scratch AS runtime

WORKDIR /september

COPY --from=build /source/september/september ./september

EXPOSE 80

ENTRYPOINT ["./september"]
