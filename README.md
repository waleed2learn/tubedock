# TubeDock

**yt-dlp, but pleasant.** A modern, native desktop GUI for [yt-dlp](https://github.com/yt-dlp/yt-dlp),
written in Rust with egui/eframe.

![TubeDock screenshot](docs/screenshot.png)

TubeDock wraps the full power of `yt-dlp` + `ffmpeg` in a fast, keyboard-friendly window.

## Features

- **Paste a link → pick a quality → Download.** Video presets (Best, 2160p, 1440p, 1080p, 720p,
  480p), audio-only presets (MP3 320 kbps, M4A), or your own `-f` format string.
- **Preview card** with title, channel, duration, view count, and thumbnail before you download.
- **Multiple links at once** — paste several URLs separated by whitespace or newlines; they are
  queued together.
- **Parallel downloads** (1–8 at a time, adjustable from the queue header) with per-job progress,
  speed, ETA, size, live log output, pause/resume, cancel, retry, and remove.
- **Pause & Resume** — pause a queued or downloading job to free its concurrency slot while keeping
  partial fragments for later. Paused jobs stay under **Active** and survive *Clear finished*, but
  are not counted as downloading. Resume reuses the job's original settings and playlist progress.
- **Filters** for All / Active / Done / Failed, plus *Clear finished*.
- **Playlists** — automatic single-video vs playlist detection. Playlists show their title, video
  count, and destination folder before download; all videos are saved into one folder named after
  the sanitized playlist title. A **Number videos in playlist order** toggle (on by default) names
  files `001 - Title.ext`, `002 - Title.ext`, … using the original playlist position, so order is
  preserved and duplicate titles never collide. Unavailable/private videos are skipped while the
  rest continue; failures are listed with reasons; retrying skips files that already finished; and
  temporary download fragments are cleaned up automatically.
- **Subtitles** (manual or auto-generated), **SponsorBlock** skipping (via ffmpeg), embedded
  thumbnails/metadata, container choice (Auto / MP4 / MKV / WebM), and custom filename templates.
- **Network & access** options: cookies from a browser (Chrome, Chromium, Firefox, Edge, Brave,
  Opera, Vivaldi, Safari), speed limit, proxy, and extra yt-dlp arguments.
- **Settings** for tool paths, download folder (with a built-in folder picker), concurrency,
  playlist numbering, and four accent colours applied live.
- **Dependency check** in the top bar (yt-dlp / ffmpeg) and a one-click `yt-dlp -U` update.
- **Desktop integration** — built-in folder browser, *Open downloads folder*, and a `.desktop`
  launcher with icon.

## Supported platforms

- **Linux x86_64** (X11 or Wayland, OpenGL) is the supported and tested platform. Development and
  release builds are verified on Linux; the current test environment is Debian 13 (trixie).
- Release archives are built on GitHub Actions `ubuntu-latest` for
  `x86_64-unknown-linux-gnu`. They may require a reasonably recent glibc; if the prebuilt binary
  does not start on your distribution, build from source.
- Windows and macOS are **not currently supported or tested**. The installer, `.desktop` entry,
  folder-opening shortcut, and cookie browser options target Linux desktops.

## Dependencies

**Runtime**

- [yt-dlp](https://github.com/yt-dlp/yt-dlp) — **use a recent version**; YouTube changes frequently
  and breaks older builds. A user-level binary in `~/.local/bin` (or `pipx`/`pip`) is recommended
  because it can self-update. Distro packages can go stale and refuse `-U`.
- [ffmpeg](https://ffmpeg.org/) — required for merging separate video/audio streams and for MP3/M4A
  extraction.
- [Deno](https://deno.com/) 2.3+ — the JavaScript runtime yt-dlp uses to solve YouTube's JavaScript
  challenges. Without it, yt-dlp warns that no supported runtime is available and YouTube downloads
  can fail with `HTTP Error 403: Forbidden`. Install it with
  `curl -fsSL https://deno.land/install.sh | sh`; TubeDock passes `~/.deno/bin` and `~/.local/bin`
  to yt-dlp even when launched from a desktop menu. (If you prefer Node, yt-dlp requires Node 22+ and
  `--js-runtimes node` in **Settings → Tools → Extra yt-dlp arguments**.)
- `xdg-open` — used to open the downloads folder (normally provided by the desktop environment).
- Optional: `xclip`, `xsel`, or `wl-paste` for the **Paste** button. `Ctrl+V` inside the input box
  works without them.

TubeDock looks for tools in `PATH` plus `~/.local/bin`, `~/.deno/bin`, `~/.cargo/bin`, and `~/bin`,
so it still finds `yt-dlp` and Deno when started from a desktop launcher with a minimal environment.
Custom paths can be set in **Settings → Tools**.

**Build-time**

- A stable Rust toolchain with Cargo (built and tested with Rust 1.100.1) and a C linker
  (`build-essential` on Debian/Ubuntu).
- On minimal Linux installations, X11/Wayland/OpenGL development packages; see
  [Build from source](#build-from-source). Dependencies are locked by `Cargo.lock`.

## Installation

### Prebuilt binary (Linux x86_64)

Download the latest release archive and `SHA256SUMS` from the
[Releases](https://github.com/waleed2learn/tubedock/releases) page, then verify and install:

```bash
# Run this in the directory containing both downloaded files (example: v0.1.0)
sha256sum -c SHA256SUMS
tar -xzf tubedock-v0.1.0-x86_64-unknown-linux-gnu.tar.gz
mkdir -p ~/.local/bin
install -m 755 tubedock-v0.1.0-x86_64-unknown-linux-gnu/tubedock ~/.local/bin/tubedock
```

Make sure `~/.local/bin` is on your `PATH`. For a desktop launcher and icon, use
[`./install.sh`](#install-for-the-current-user-optional) from a source checkout, or copy the
desktop entry and icons as described there.

Release binaries are unsigned. Always verify `SHA256SUMS`; if you need stronger provenance, build
from source using the audited `Cargo.lock`.

### Build from source

```bash
git clone https://github.com/waleed2learn/tubedock.git
cd tubedock
cargo build --release --locked
./target/release/tubedock
```

On minimal Debian/Ubuntu systems, install build dependencies first:

```bash
sudo apt install build-essential pkg-config \
  libxkbcommon-dev libwayland-dev libx11-dev libgl1-mesa-dev \
  libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev
```

The release binary is `target/release/tubedock` (about 9 MB).

#### Install for the current user (optional)

`./install.sh` builds the release binary if needed and installs it for the current user:

| What | Where |
| --- | --- |
| Binary | `~/.local/bin/tubedock` |
| Desktop entry | `~/.local/share/applications/tubedock.desktop` |
| Icons | `~/.local/share/icons/hicolor/{256x256,64x64}/apps/tubedock.png` |

After that TubeDock appears in your application launcher as **TubeDock** (you may need to log out
and back in or refresh the desktop database on some desktops).

### Updating yt-dlp

If `yt-dlp -U` reports that the version was installed via `apt`, install a user-level copy:

```bash
mkdir -p ~/.local/bin
curl -L -o ~/.local/bin/yt-dlp https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp
chmod +x ~/.local/bin/yt-dlp
```

As long as `~/.local/bin` comes before `/usr/bin` in `PATH` (or TubeDock is pointed at it in
**Settings → Tools**), TubeDock will use it, and **Settings → Tools → Update yt-dlp** will keep it
fresh.

## Usage

1. Paste a video, playlist, or direct-media URL into the box on the left (`Ctrl+V`, the **Paste**
   button, or type it). Press **Enter** or click **Analyze** to fetch the title and thumbnail.
2. Pick a **Quality** preset (and optionally a container). Audio presets hide the container
   selector. Choosing **Custom** reveals a format field where you can enter any `yt-dlp -f`
   expression.
3. Toggle **Playlist**, **Number videos in playlist order**, **Subtitles** (manual or
   auto-generated), **Skip sponsors**, or open **More options** for embedded thumbnails/metadata and
   the full settings dialog.
4. Choose the destination under **Save to** (click **Change** for the folder browser).
5. Click **Download** (or press **Ctrl+Enter**). Multiple links in the input are detected
   automatically and queued together.

Downloads appear in the **Downloads** panel on the right. Each card shows live progress, speed, ETA,
and size; expand **Show log** to see yt-dlp output. Queued and running jobs can be paused and
resumed; pausing is unavailable during post-processing. Cancelled jobs can be retried; finished jobs
can be removed or cleared in bulk.

### Keyboard shortcuts

| Shortcut | Action |
| --- | --- |
| `Enter` (in the URL box) | Analyze the link |
| `Ctrl+Enter` | Start the download(s) |
| `Esc` | Close the folder picker / settings dialog |

## Playlists

TubeDock detects whether a link points to a single video or a playlist when you analyze it. The
preview card shows **`PLAYLIST · N videos`**, the playlist title, the destination folder, and a
warning if some entries look unavailable.

### Downloading a playlist

1. Paste the playlist (or channel/videos) URL and press **Enter** or **Analyze**.
2. Leave **Playlist** enabled (sidebar toggle, or **Settings → Behaviour → Download playlists**).
3. Choose whether to enable **Number videos in playlist order** — it is **on by default**.
4. Click **Download playlist (N)**.

All videos are saved into a single folder:

```text
<download dir>/<sanitized playlist title>/
```

No per-video subfolders are created. The folder name is derived from the playlist title with
control characters and `/ \ : * ? " < > |` replaced by spaces, surrounding dots/spaces trimmed, and
length capped at 120 characters; an empty or unsafe title becomes `Playlist`.

The playlist card shows overall progress, the currently downloading video, saved/failed counts, and
an expandable **Show playlist** checklist with each item's state (waiting, downloading, saved,
already saved, or failed). A completed card includes the folder name and lets you open the playlist
folder directly.

### Video numbering

When **Number videos in playlist order** is on (default), the output template is:

```text
%(playlist_index)03d - %(title)s.%(ext)s
```

This produces zero-padded, stable names using the **original playlist position**, not completion
order:

```text
001 - Introduction.mp4
002 - Installing the tools.mp4
003 - First project.mp4
```

- `%(playlist_index)s` is yt-dlp's 1-based original playlist index, so filenames stay in playlist
  order even when some entries are skipped or jobs are queued together.
- Duplicate video titles cannot collide because each file has a distinct index prefix. For
  playlists longer than 999 items the index grows naturally (for example `1000 - …`).
- Skipping an unavailable/private entry leaves a gap in the numbering, preserving the original
  playlist positions for the entries that did download.

When the toggle is **off**, the playlist still goes into its own folder, but your configured
filename template is used:

```text
<download dir>/<playlist title>/<video title> [<id>].<ext>
```

The default template includes `%(id)s`, so duplicate titles remain distinct. A custom template
without `%(id)s` can overwrite files with identical titles.

The numbering toggle is available in the sidebar (when **Playlist** is enabled), in
**Settings → Behaviour**, and in `~/.config/tubedock/config.json` as `number_playlist`.

### Unavailable videos, failures, pause/resume, cancellation, and retries

- Playlists run with yt-dlp's `--ignore-errors`, so unavailable, private, deleted, or region-blocked
  entries are skipped while the rest continue. Unavailable entries are flagged in the preview when
  metadata reports them.
- Any entries that fail are listed in the playlist checklist with their error message. The card
  shows totals such as `2 of 3 saved` and a failure count so partial results are obvious.
- **Retry** re-runs the playlist and lets yt-dlp skip files that already exist (`already saved`).
  Only missing items are downloaded. Permanently unavailable/private entries will fail again.
- **Pause** terminates the job's process group but keeps its temporary fragments and playlist
  folder so **Resume** can continue where it left off. Saved and failed playlist items are kept,
  the interrupted item returns to waiting, and the concurrency slot is freed.
- **Cancel** terminates the job's process group and removes its temporary fragments. On a paused
  job, Cancel removes its temporary fragments directly. Each job gets its own temporary directory
  under the system temp directory (`tubedock-<pid>-<id>`), and finished intermediates are moved
  into the destination. If a cancelled playlist saved nothing, its empty playlist folder is removed
  too. Paused temporary files are cleaned up when the job is cancelled, removed, or when the app
  exits.
- If no video can be downloaded at all, the job reports *"No downloadable videos were found in this
  playlist."*

### Playlist limitations

- **Multiple links at once:** only the first link in the input box is analyzed. If you paste several
  links together, additional playlist URLs are queued as ordinary jobs and do **not** get the
  dedicated playlist folder/numbering treatment. Analyze and download playlists one at a time.
- **Very large playlists/channels:** metadata lookup lists all entries and times out after 60
  seconds. Channels with thousands of videos can take a long time to analyze, and the checklist can
  be long.
- **Metadata failure fallback:** if metadata lookup fails, pressing Download anyway falls back to a
  plain yt-dlp job without a dedicated playlist folder or numbering.
- **Within-job order:** a single playlist job processes its entries sequentially inside yt-dlp; the
  parallel download setting applies across separate jobs.
- **Disabled playlist support:** if **Download playlists** is turned off, a playlist link is treated
  as a single video and yt-dlp's normal single-video behavior applies.

## Configuration

Settings are stored in `~/.config/tubedock/config.json`. Most fields are editable from the
**Settings** dialog (gear icon in the top-right); the same file can be edited by hand:

| Key | Default | Meaning |
| --- | --- | --- |
| `download_dir` | `~/Downloads` | Output folder |
| `filename_template` | `%(title)s [%(id)s].%(ext)s` | yt-dlp output template |
| `preset` | `P1080` | `Best`, `P2160`, `P1440`, `P1080`, `P720`, `P480`, `Mp3`, `M4a`, `Custom` |
| `container` | `Auto` | `Auto`, `Mp4`, `Mkv`, `Webm` |
| `concurrency` | `2` | Parallel downloads (1–8) |
| `playlist` | `true` | Download whole playlists when a playlist URL is given |
| `number_playlist` | `true` | Prefix playlist files with `001 - `, `002 - `… in playlist order |
| `subtitles` / `auto_subs` | `false` | Embed manual / auto-generated subtitles (English) |
| `embed_thumb` / `embed_meta` | `true` | Embed thumbnail / metadata |
| `sponsorblock` | `false` | Remove SponsorBlock segments with ffmpeg |
| `custom_format` | `bv*[height<=1080]+ba/b[height<=1080]/b` | Format string used by the Custom preset |
| `cookie_browser` | `""` | Browser to read cookies from (for bot checks / private content) |
| `rate_limit` | `""` | e.g. `2M` (passed to `--limit-rate`) |
| `proxy` | `""` | Passed to `--proxy` |
| `extra_args` | `""` | Extra yt-dlp arguments, split shell-style |
| `ytdlp_path` / `ffmpeg_path` | `yt-dlp` / `ffmpeg` | Tool names or absolute paths |
| `accent` | `0` | Accent colour index (0–3: Indigo, Teal, Rose, Amber) |

## Troubleshooting

- **"Sign in to confirm you're not a bot" / YouTube errors** — update yt-dlp first. If needed, set
  **Settings → Network & access → Cookies from browser** to a browser where you are signed in to
  YouTube. TubeDock never stores cookie values; yt-dlp reads them from the browser profile.
- **A link never resolves** — metadata lookups time out after 60 seconds and report the error.
  Huge playlists/channels may need more time than the timeout allows; try a direct video URL or a
  smaller playlist.
- **Playlist files are not in a folder or are not numbered** — make sure the playlist was analyzed
  before downloading, **Playlist** and **Number videos in playlist order** are enabled, and you
  pasted one playlist URL at a time. Also check the note about metadata-failure fallback above.
- **Some playlist videos are missing** — expand **Show playlist** on the job card to see per-item
  errors, then retry. Deleted, private, members-only, or region-blocked videos cannot be downloaded
  without the appropriate access.
- **MP3 / merged downloads fail** — make sure `ffmpeg` is installed and its path is correct in
  **Settings → Tools**.
- **Paste button does nothing** — install `xclip` (X11), `xsel`, or `wl-clipboard` (Wayland);
  `Ctrl+C` / `Ctrl+V` in the URL box always works.
- **"Update yt-dlp" says it is managed by apt** — install a user-level yt-dlp as described in
  [Updating yt-dlp](#updating-yt-dlp).
- **The window does not start on Wayland/X11** — ensure OpenGL drivers and a working X11 or Wayland
  session are available. Try `WAYLAND_DISPLAY= tubedock` to force X11/XWayland when a Wayland
  session is misbehaving.
- **Release binary fails to start with a glibc/version error** — your distribution is older than
  the CI runner used to build it. Build from source with your system toolchain.

## Testing

```bash
cargo test --locked --all-targets
cargo clippy --locked --all-targets
```

Unit tests cover playlist folder/file sanitization, yt-dlp argument building for single videos and
numbered/unnumbered playlists, playlist item parsing, skipped-entry detection, playlist metadata
parsing, and pause/resume lifecycle handling (queued pause, temp-dir preservation, PID-insert races,
and playlist item suspension). See [CONTRIBUTING.md](CONTRIBUTING.md) for the manual GUI test
checklist.

## Releases

- Latest release: see the [Releases](https://github.com/waleed2learn/tubedock/releases) page.
- Versioning follows [Semantic Versioning](https://semver.org/); changes are documented in
  [CHANGELOG.md](CHANGELOG.md).
- Pushing a tag such as `v0.1.0` triggers the [Release workflow](.github/workflows/release.yml),
  which verifies that the tag matches `Cargo.toml`, runs the tests, builds the Linux x86_64 binary
  in release mode, and publishes:
  - `tubedock-vX.Y.Z-x86_64-unknown-linux-gnu.tar.gz` (binary, README, LICENSE, CHANGELOG)
  - `SHA256SUMS`
- Release notes are generated from the matching section of `CHANGELOG.md`.

### Verifying a download

```bash
sha256sum -c SHA256SUMS
```

Compare the output with the checksums shown on the release page. Release binaries are not
code-signed.

## Donations

Donations are **optional** and completely voluntary. TubeDock is free and open-source software;
donating does not unlock features or create a support contract. The application contains no payment
processing, no telemetry, and no wallet functionality.

```text
CRYPTO_CURRENCY = USDT
NETWORK = TRON (TRC-20)
WALLET_ADDRESS = TA56H7ztQWLucNJSVS4KAMzuVJt7rc7ot6
```

- **Cryptocurrency:** `USDT`
- **Exact blockchain network:** `TRON (TRC-20)`
- **Wallet address:** `TA56H7ztQWLucNJSVS4KAMzuVJt7rc7ot6`

Wallet address (copy):

```text
TA56H7ztQWLucNJSVS4KAMzuVJt7rc7ot6
```

Important:

- Only send **USDT on the TRON (TRC-20)** network to the wallet address above. Sending funds through an
  incompatible network may result in **permanent loss**.
- Never share a private key, recovery phrase, or seed phrase with anyone. The maintainer will never
  ask for one.
- Double-check the cryptocurrency, network, and wallet address before sending. Cryptocurrency
  transfers are irreversible.

## Legal and responsible use

TubeDock is an independent, unofficial front-end for `yt-dlp`. It is not affiliated with, endorsed
by, or sponsored by YouTube, Google, or any other platform. YouTube is a trademark of Google LLC.

TubeDock only automates running `yt-dlp` and `ffmpeg` on your own computer. You are responsible for
how you use it. Respect copyright and other intellectual-property rights, comply with all applicable
laws and regulations, and follow the terms of service, usage policies, and robots directives of any
site you access. Only download content that you own, that is licensed for reuse (for example under
Creative Commons), or that you otherwise have permission to download. Do not use TubeDock to
infringe copyright, bypass DRM or paywalls, or circumvent access controls. The maintainers do not
condone or support piracy or unauthorized downloading.

## Security

Please report security vulnerabilities privately as described in [SECURITY.md](SECURITY.md). Do not
open a public issue containing secrets, cookies, or exploit details.

TubeDock does not store passwords, API keys, cookies, or wallet secrets. Its configuration file
(`~/.config/tubedock/config.json`) stores UI settings and optional tool paths/arguments; keep it
private if you include a proxy URL or extra arguments with credentials.

## Contributing

Contributions are welcome! Read [CONTRIBUTING.md](CONTRIBUTING.md) for development setup, checks,
the manual GUI test checklist, and the release process. Bug and feature request templates are in
`.github/ISSUE_TEMPLATE/`.

## License

TubeDock is licensed under the [MIT License](LICENSE). Third-party dependencies remain under their
respective licenses; see `Cargo.toml` and `Cargo.lock`.

## Project layout

```text
src/
  main.rs      window setup + procedurally drawn window icon
  app.rs       application state, engine events, top bar, sidebar shell, status bar, toasts
  views.rs     sidebar cards, download queue and job cards, settings dialog
  engine.rs    yt-dlp command building, worker threads, progress/log parsing, tool checks
  media.rs     metadata lookup (yt-dlp -J) and thumbnail fetching
  theme.rs     palettes (4 accents), fonts, painting helpers
  widgets.rs   custom-painted buttons, chips, icons, toggles, stepper, pills
  picker.rs    folder browser overlay
  config.rs    persisted settings (serde)
assets/        app icons (SVG + PNG)
docs/          README screenshot
.github/       CI/release workflows, issue templates, pull request template
install.sh     per-user installer (binary, desktop entry, icons)
tubedock.desktop  launcher template
Cargo.toml / Cargo.lock  Rust manifest and locked dependencies
```
