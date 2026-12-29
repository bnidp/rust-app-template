# rust-app-template

A template repository for a Rust service on the bnidp platform: axum and tokio, JSON logs,
`/healthz`, `/readyz`, Prometheus metrics on a port of their own, one example route, a distroless
non-root image for linux/amd64 and linux/arm64, Helm values for the platform chart and thin CI
callers. Adapted from the Rust template of
[homelab-selfuryon](https://github.com/homelab-selfuryon) (see `NOTICE`).

## What is in it

| Path | What |
|---|---|
| `src/` | The service. `config.rs`: every setting is a required environment variable. `routes.rs`: `/healthz`, `/readyz`, `/v1/hello`. `metrics.rs`: `/metrics` on `METRICS_PORT` only. |
| `Containerfile` | Multi-stage: Rust build stage, `gcr.io/distroless/cc-debian13:nonroot`, both pinned by digest, user 65532. |
| `deploy/values.yaml`, `values-{preview,staging,prod}.yaml` | Values of `charts/app` (chartpack values under `app`). No image tag, host or platform label: the platform provides them. |
| `mise.toml` | Tools and the tasks `dev`, `test`, `lint`, `fmt`, `image`. |
| `.github/workflows/` | `ci`, `preview`, `release` call the reusable workflows of `bnidp/.github`; `release-please` makes release PRs and starts `release`. |

## Development

```sh
mise install && lefthook install
mise run dev      # PORT 8080, metrics on 9090
mise run test
mise run lint     # rustfmt, clippy -D warnings, cargo-deny, toolchain match with the Containerfile
mise run fmt
mise run image    # linux/arm64 image <directory>:dev
```

## After "Use this template"

1. Rename the package in `Cargo.toml` and the crate in `src/main.rs` and `tests/*.rs`
   (`rust_app_template`), then `cargo update --workspace`. The binary stays `app`.
2. Set `@bnidp/<team>` in `.github/CODEOWNERS`.
3. Replace the placeholder SHA of the reusable workflows (below).
4. Add the app to the catalog of `bnidp/platform`; the repository name is the app name.
5. Settings > Actions > General: allow GitHub Actions to create pull requests (release-please).

### Placeholders to replace

`bnidp/.github` is not published yet, so every call of its reusable workflows pins the all-zero SHA
`0000000000000000000000000000000000000000 # v0.0.0`. Replace SHA and version comment with the commit
and tag of the published `bnidp/.github` in:

- `.github/workflows/ci.yaml` (`rust-ci.yaml`, `lint-workflows.yaml`)
- `.github/workflows/preview.yaml` (`app-preview.yaml`)
- `.github/workflows/release.yaml` (`app-release.yaml`)

Renovate keeps them current afterwards.

## Delivery

- **Pull request**: `ci.yaml` runs `rust-ci` and `lint-workflows`. With the label `preview` (branches
  of this repository only), `preview.yaml` builds and signs `ghcr.io/bnidp/<app>:pr-<n>-<head sha>`.
- **main**: release-please opens a release PR. Merging it creates the tag `v<version>` and starts
  `release.yaml`.
- **Tag `v*`**: `app-release` builds both platforms, scans, signs and attests the image and only
  then publishes the tag. Kargo discovers the tag and promotes it; nothing here writes to `gitops`.

Commits follow [Conventional Commits](https://www.conventionalcommits.org/).
