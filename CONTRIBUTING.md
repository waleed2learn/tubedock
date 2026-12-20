# Contributing to TubeDock

Thanks for your interest in improving TubeDock! Bug reports, documentation
fixes, tests, and focused code changes are welcome.

## Before you start

- Search existing issues and pull requests to avoid duplicates.
- For security vulnerabilities, follow [SECURITY.md](SECURITY.md) instead of
  opening a public issue.
- For large features or UI changes, open a feature request first so the design
  can be discussed.
- Be respectful and constructive. Harassment, piracy requests, and attempts to
  distribute copyrighted media or credentials are not welcome.

## Development setup

TubeDock targets **Linux** with X11 or Wayland. You will need:

- A stable Rust toolchain (built and tested with Rust 1.100.1)
- A recent [yt-dlp](https://github.com/yt-dlp/yt-dlp) and [ffmpeg](https://ffmpeg.org/)
- On minimal Debian/Ubuntu installations, the usual build tooling and
  X11/Wayland/OpenGL development packages:

```bash
sudo apt install build-essential pkg-config \
  libxkbcommon-dev libwayland-dev libx11-dev libgl1-mesa-dev \
  libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev
```

Clone the repository and run the app from the debug build:

```bash
git clone https://github.com/waleed2learn/tubedock.git
cd tubedock
cargo build --locked
./target/debug/tubedock
```

## Checks before opening a pull request

Run all of these locally:

```bash
cargo test --locked --all-targets
cargo clippy --locked --all-targets
cargo build --locked --release
```

`cargo test` covers playlist folder/file sanitization, yt-dlp argument
construction, playlist item and metadata parsing, and skipped-entry detection.
Because the GUI is a native window, some behaviour still needs a manual check:

- Single video: analyze, preview card appears, download lands directly in the
  destination folder (no playlist subfolder).
- Playlist: analyze, preview shows `PLAYLIST · N videos` and the destination
  folder; download creates one folder with numbered files in playlist order.
- Toggle **Number videos in playlist order** off/on and confirm the filenames.
- Playlist with an unavailable/private entry: other items finish, failures are
  listed with a reason, and retry skips already-saved files.
- Cancel and retry an in-progress download; no temporary fragments remain.
- Sidebar layout at the default window size: toggles and **More options** fit.

Please do not commit real cookies, tokens, personal paths, downloaded
copyrighted media, or screenshots containing private information.

## Coding guidelines

- Keep changes focused; avoid unrelated refactors or new dependencies unless
  they are clearly justified.
- Preserve existing single-video behaviour and persisted configuration
  compatibility.
- Use `Command` arguments (never a shell) when invoking `yt-dlp`/`ffmpeg`, and
  keep user-provided paths and playlist titles sanitized.
- Prefer yt-dlp's native flags and output templates over re-implementing
  download logic.
- Keep UI text clear and consistent with the existing egui widgets in
  `src/widgets.rs`.
- Update `README.md` and `CHANGELOG.md` when behaviour or user-facing options
  change.

## Pull requests

1. Fork the repository and create a branch from `main`.
2. Make your change and add or update tests where practical.
3. Run the checks above.
4. Fill out the pull request template, including what you tested manually.
5. Link any related issue.

By contributing, you agree that your contributions are licensed under the
project's [MIT License](LICENSE).

## Releasing (maintainers)

1. Update the version in `Cargo.toml` (SemVer) and add a matching section to
   `CHANGELOG.md`.
2. Commit and push the changes.
3. Create and push a signed or annotated tag, for example `v0.1.0`.
4. The **Release** GitHub Actions workflow verifies the tag matches
   `Cargo.toml`, runs the tests, builds the Linux x86_64 binary, packages it
   with checksums, and publishes a GitHub Release.
5. Verify the release assets and `SHA256SUMS` on the Releases page.
