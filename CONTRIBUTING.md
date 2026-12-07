# Contributing

Thanks for wanting to help. Pull requests are welcome.

Unmissed is very early, so code, APIs and plans change fast. A few habits keep your work from going to waste.

## Before you open a pull request

- **Small fixes**, like a typo or an obvious bug: open the pull request straight away.
- **Anything bigger**, like a new feature or a change in behaviour: open an issue or start a [Discussion](https://github.com/unmissed/unmissed/discussions) first, so we can agree on the approach before you write the code.
- **Keep it small and focused.** One change per pull request. Small pull requests get reviewed sooner.
- **Run the checks** before you push. `cargo fmt` and `bun run check:fix` fix the formatting. `scripts/check` runs the checks your change needs, skipping the Rust build and tests when only docs or images changed; `scripts/check --all` runs everything CI runs:

  ```sh
  scripts/check
  ```

  CI runs the same checks on [Blacksmith](https://www.blacksmith.sh) runners.

To set up your machine, follow [Development](README.md#development) in the README.

The `unmissed` CLI lives in its own repo, [unmissed/cli](https://github.com/unmissed/cli). Report its bugs and send its pull requests there.

## Other ways to help

- **Report a bug.** [Open a bug report](https://github.com/unmissed/unmissed/issues/new?template=bug_report.yml) with the steps that cause it.
- **Ask for a source.** If a service that sends you webhooks isn't supported yet, [request a source integration](https://github.com/unmissed/unmissed/issues/new?template=source_integration.yml).
- **Share ideas and questions** in [Discussions](https://github.com/unmissed/unmissed/discussions).

Found a security problem? Don't open an issue or a pull request. Follow [SECURITY.md](SECURITY.md) instead.
