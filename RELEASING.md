# Releasing the CLI

The CLI in `cli/` is released with [dist](https://opensource.axo.dev/cargo-dist/). Pushing a tag like `unmissed-cli-v0.2.0` builds it for macOS and Linux, publishes a GitHub release with the install script, and updates the formula in [unmissed/homebrew-tap](https://github.com/unmissed/homebrew-tap). Only tags that start with `unmissed-cli-` do this, and the server is never part of it.

To cut a release:

1. Bump `version` in `cli/Cargo.toml`, run `cargo check` in `cli/` to update `cli/Cargo.lock`, and merge that to `main`.
2. Tag the merged commit and push the tag:

   ```sh
   git switch main && git pull
   git tag unmissed-cli-v0.2.0
   git push origin unmissed-cli-v0.2.0
   ```

3. Watch the Release workflow in Actions. When it's green, the release and the formula are live.

A version with a suffix, like `unmissed-cli-v0.2.0-beta.1`, is published as a prerelease and skips Homebrew.

Wait for one release to finish before you tag the next, so an older run can't overwrite a newer formula.

The install script is downloaded from the release marked latest, so that must always be a CLI release. Create any other release in this repo with "Set as the latest release" unticked, or `gh release create --latest=false`.

## Changing the release setup

The settings live in `dist-workspace.toml`. The workflow in `.github/workflows/unmissed-cli-release.yml` is generated from them, so don't edit it by hand. After changing the settings, regenerate it with the dist version named in `cargo-dist-version`:

```sh
dist generate
```

Pull requests run `dist plan`, which fails if the workflow no longer matches the settings.

The Homebrew job pushes to the tap with the `HOMEBREW_TAP_TOKEN` secret, a fine-grained token with Contents read and write on `unmissed/homebrew-tap` only.
