# Security Policy

## Supported versions

| Version | Supported |
| --- | --- |
| 0.1.x | Yes |
| Older / untagged builds | No |

## Reporting a vulnerability

Please report security vulnerabilities **privately** using GitHub's private
vulnerability reporting:

1. Open the repository's **Security** tab.
2. Select **Report a vulnerability** (GitHub Security Advisories).
3. Include a clear description, affected version, steps to reproduce, and the
   potential impact.

If private reporting is unavailable, open a public issue that asks the
maintainer for a private contact channel **without including vulnerability
details or sensitive data**.

Please do **not** include any of the following in a report, issue, log, or
screenshot:

- Browser cookies, session tokens, or YouTube authentication data
- Passwords, API keys, private keys, or recovery/seed phrases
- `.env` files or `~/.config/tubedock/config.json` containing personal data
- Personal download URLs or file paths (redact them first)

## What to expect

This is a volunteer-maintained project. Reports are reviewed on a best-effort
basis, and the maintainer will try to acknowledge valid reports, discuss a fix,
and coordinate disclosure before details are published.

## Scope

In scope:

- TubeDock's Rust source code, build scripts, installer, and release packaging
- Cases where TubeDock leaks local files, credentials, or browser data, or
  executes untrusted commands unexpectedly
- Supply-chain issues in dependencies pinned by `Cargo.lock`

Out of scope:

- Vulnerabilities in `yt-dlp`, `ffmpeg`, browsers, or operating-system components
  (report those to the respective projects)
- Website behaviour or changes that require updating `yt-dlp`
- Issues that only affect a machine already compromised by other means

## How TubeDock handles credentials

TubeDock itself does not store passwords, API keys, cookies, or wallet secrets.
When **Cookies from browser** is enabled, TubeDock passes
`--cookies-from-browser <browser>` to the local `yt-dlp` process; `yt-dlp`
reads the cookies directly from that browser profile. No cookie values are
written to TubeDock's configuration or logs.
