# Changelog

All notable changes to TubeDock are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/)
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- Per-job Pause/Resume for queued and running downloads. Pausing stops the job's
  process group, keeps partial files in its per-job temp directory for resuming,
  and frees the concurrency slot. Paused jobs stay under **Active** and survive
  **Clear finished**, but are not counted as downloading or in total speed.
  Resume reuses the job's original settings and preserves saved/failed playlist
  items. Cancel or Remove on a paused job deletes its temporary files, and
  paused jobs' temporary files are cleaned up on app exit.

### Fixed

- Arabic text now renders correctly in the UI: added Arabic font fallback,
  contextual Arabic letter shaping (including lam-alef ligatures), and
  right-to-left/Bidi visual ordering for display-only text, while keeping
  paths, filenames, logs, and download data in their original logical form.
- yt-dlp child processes now receive a `PATH` that also includes
  `~/.local/bin`, `~/.deno/bin`, `~/.cargo/bin` and `~/bin`, so a Deno
  JavaScript runtime installed in a per-user folder is found even when
  TubeDock is launched from the desktop menu with a minimal environment.
- Playlist jobs now stop early after 5 consecutive HTTP 403 failures and show
  an actionable message instead of trying every remaining video. A successful
  video resets the counter, and retrying still skips files that already
  finished.
- Added a warning in the top bar and **Settings → Tools** when yt-dlp has no
  supported JavaScript runtime (Deno 2.3+), which is a common cause of
  YouTube `HTTP Error 403: Forbidden` failures. README now lists Deno as a
  runtime dependency.

## [0.1.0] - 2026-12-20

Initial public release.

### Added

- Native Linux desktop GUI (Rust + egui/eframe) for `yt-dlp` and `ffmpeg`.
- Link analysis with a preview card showing title, channel, duration, view count,
  thumbnail, and playlist details.
- Video quality presets (Best, 2160p, 1440p, 1080p, 720p, 480p), audio presets
  (MP3 320 kbps, M4A), and custom `-f` format strings.
- Container selection (Auto, MP4, MKV, WebM).
- Multiple links queued at once, with 1–8 parallel downloads, per-job progress,
  speed, ETA, size, live log, cancel, retry, remove, filters, and *Clear
  finished*.
- Playlist downloads:
  - Automatic single-video vs playlist detection with preview of playlist title,
    video count, destination folder, and unavailable-entry warnings.
  - All videos saved in one folder named from the sanitized playlist title.
  - **Number videos in playlist order** toggle (on by default), saving files as
    `001 - Title.ext`, `002 - Title.ext`, … using the original playlist index.
  - Unavailable/private entries skipped with `--ignore-errors`; failed items
    listed with their reason at the end.
  - Playlist card with overall progress, current video, saved/failed counts, and
    expandable per-item checklist.
  - Retry that skips already-downloaded files, per-job temporary directories,
    cleanup on cancel/finish, and empty playlist-folder cleanup.
- Subtitles (manual or auto-generated), SponsorBlock removal, embedded
  thumbnails and metadata, custom filename templates.
- Network and access options: cookies from a browser, speed limit, proxy, and
  extra `yt-dlp` arguments.
- Settings dialog with tool paths, download folder browser, concurrency,
  playlist numbering, and four accent colour themes.
- Dependency check for `yt-dlp`/`ffmpeg` and one-click `yt-dlp -U` update.
- User-level installer (`install.sh`) with desktop entry and hicolor icons.
- Unit tests for playlist sanitization, argument building, output parsing, and
  metadata parsing.
- GitHub Actions CI (tests, Clippy, dependency audit, release build) and
  automated Linux release packaging with SHA-256 checksums.

[0.1.0]: https://github.com/waleed2learn/tubedock/releases/tag/v0.1.0
