import? 'cargo.just'

set allow-duplicate-recipes := true

name := "september"
ghcr_repo := "ghcr.io/gemrest/" + name
gitlab_repo := "registry.gitlab.com/gemrest/" + name
docker_hub_repo := "docker.io/fuwn/" + name

default:
  @just --list

fetch:
  #!/bin/sh
  set -eu

  download=$(mktemp ./cargo.just.XXXXXXXX)

  trap 'rm -f "$download"' EXIT
  curl -fsS https://raw.githubusercontent.com/Fuwn/justfiles/a6ca8a1b0475966ad10b68c44311ba3cb8b72a31/cargo.just > "$download"
  mv "$download" cargo.just

fmt:
  RUSTUP_TOOLCHAIN=nightly cargo fmt

# Build both architectures, then publish `latest` and the checked-out tag.
publish-images:
  #!/usr/bin/env bash

  set -euo pipefail

  if [[ -n "$(git status --porcelain --untracked-files=all)" ]]; then
    echo "Release checkout must be clean." >&2
    exit 1
  fi

  git_tag="$(git describe --tags --exact-match HEAD)"
  docker_tag="${git_tag#v}"

  docker buildx build \
    --platform linux/amd64,linux/arm64 \
    --file Dockerfile \
    --tag "{{ghcr_repo}}:latest" \
    --tag "{{ghcr_repo}}:${docker_tag}" \
    --tag "{{gitlab_repo}}:latest" \
    --tag "{{gitlab_repo}}:${docker_tag}" \
    --tag "{{docker_hub_repo}}:latest" \
    --tag "{{docker_hub_repo}}:${docker_tag}" \
    --push \
    .
