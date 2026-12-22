# Changelog

All notable changes to AgyFlip are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and versions follow
[Semantic Versioning](https://semver.org/).

## [Unreleased]

## [0.4.5] - 2026-12-22

### Fixed

- Recognize an existing Antigravity unified sign-in file and update it on a confirmed switch.
  Keyring-only installations keep their existing storage. No account migration is required.
- Stop before closing the desktop app if the saved sign-ins disagree. Recheck all selected
  copies after startup and show an unconfirmed account if verification fails.

## [0.4.4] - 2026-12-15

### Fixed

- Recognize Antigravity 2.40.1's unified personal sign-in and avoid reusing stale legacy
  credentials after sign-out. If the shared session is missing, sign in once in the desktop app.
- Check the saved account again after the desktop app and its background service start.
  Report an unconfirmed switch if the account cannot be verified.

### Changed

- Show a note below the account list about shared sign-in with the CLI and IDE extensions.
  Switching in the desktop app may change the account used by these clients.

## [0.4.3] - 2026-11-30

### Added

- Check for signed AgyFlip updates from the app menu and install them after confirmation.
  Checks and downloads use the app's network settings. Install the first AgyFlip release
  manually. Subsequent AgyFlip releases use the same account and preference storage.

### Changed

- Rename the app to AgyFlip and give it its own app ID, account store and credential service.
  OrbitSwitch can remain installed with its data. Re-add any additional accounts and set up
  app preferences in AgyFlip. See [running alongside OrbitSwitch](docs/release.md#running-alongside-orbitswitch).
- Give AgyFlip its own app icon and menu bar mark.

## [0.4.2] - 2026-11-27

### Fixed

- Detect running Antigravity Desktop processes on Windows even when the installation path is
  spelled with different capitalization. This lets account switching wait for the old process
  to exit before writing credentials.
- If startup cannot be confirmed after writing the target account, ask the user to check which
  account is active in Antigravity.

## [0.4.1] - 2026-11-26

### Changed

- Turn off Antigravity plan and quota requests for new and upgrading users. To start querying, enable
  **Show plans and quota** in the app menu and confirm the account-risk notice. This preference is
  saved across restarts. The quota refresh button appears only when this setting is enabled.

### Fixed

- Fit the macOS menu bar window to the visible account list or dialog and resize it again on reopen.

## [0.4.0] - 2026-11-26

### Removed

- Keep only the Antigravity account manager, including manual switching, login and native quota
  display. Remove the other client integrations and the upstream application updater. Existing
  Antigravity sign-ins remain available, and unrelated records in earlier app storage are retained.

### Fixed

- Add a desktop network settings sheet with system networking, an optional local HTTP proxy,
  and a Google connection test that uses no account credentials.
- Scope switching to the desktop installation. Stop before credential writes if the desktop
  does not close cleanly, and confirm the saved sign-in again after it reopens.
- Retain the last confirmed identity when offline and distinguish unknown plans from Free.
- Skip quota requests for Free Antigravity accounts and show a neutral message. Continue to refresh
  the account's plan so upgrades are detected.
- Allow a per-app loopback HTTP proxy for OrbitSwitch's Google HTTPS requests, configured in
  `network.json`. Browser sign-in and its local callback use their existing routes.
- Write the verified target account email into Antigravity's personal sign-in record in the format
  used by Desktop 2.35.2.
- Verify the Keychain and fallback credential separately. If a switch fails, restore each location
  to its own previous state, including when the fallback file did not exist.

## [0.3.1] - 2026-11-24

### Removed

- Retire the dedicated Argon quota display following Antigravity's move to the shared Gemini pool.

### Fixed

- Show Antigravity quota rows only for groups with a reported usage window, including accounts that
  only receive Gemini quota.

## [0.3.0] - 2026-11-18

### Added

- Show the reported Gemini 4 Argon weekly quota with its remaining percentage and reset time.
  Use the installed Antigravity app's hub identity to request the eligible model groups.

### Fixed

- Recognize the signed-in Antigravity account through Google UserInfo when its local credentials
  lack a usable ID token, and use the same identity check when preparing a switch.

## [0.2.4] - 2026-11-16

### Fixed

- Resolve Node.js and user toolchain directories consistently when discovering and launching official
  Codex and Claude CLIs from GUI sessions with a minimal `PATH` (such as npm-installed launchers on
  macOS using `#!/usr/bin/env node`), while preserving symlinked shim entry paths (#31).
- Report missing CLI runtimes or broken CLI installations distinctly instead of showing a generic
  sign-in denial, without exposing raw subprocess output in error messages or logs (#31).
- Keep Codex's local project order and each project's expansion state when switching accounts,
  including projects matched to an existing destination ID. Every confirmed switch or **Restart**
  expands the local project section and shows the full project list, repairing accounts whose
  projects were already recovered but remained hidden in the sidebar.

## [0.2.3] - 2026-11-09

### Fixed

- Keep Codex's native local projects and their chat memberships available when switching saved
  accounts. Match duplicate projects by their primary directory, retain destination settings and
  memberships, and restore credential and project files together if writing or readback fails.
- Codex **Restart** also recovers local projects hidden in another saved account's desktop state.
  Existing source profiles, chat databases and project files are retained; ChatGPT-backed projects,
  remote memberships and account-specific desktop settings are not shared.

### Added

- Copy the original Gemini sign-in link from the waiting sheet to continue in a private window or
  another browser on the same computer. The link remains available if the default browser cannot
  open, and expires when authorization completes, is cancelled or times out.

## [0.2.2] - 2026-10-26

### Fixed

- Recover saved accounts after the 0.2.1 storage-identifier change. On first launch, merge the
  previous account registry into OrbitSwitch's current store and transfer saved Antigravity
  authorizations without replacing grants already saved by 0.2.1. Codex / Claude sessions and
  Claude Desktop bindings are retained. No account re-enrollment is needed for intact saved grants.
- Make the transfer resumable: persist copy fingerprints before credential writes, verify the
  destination before removing the source, and retain recoverable state on failure. Only the current
  OrbitSwitch store is used after completion; native client sign-ins and processes are untouched.
- Reject linked source/destination directories before transfer so a directory-link workaround cannot
  cause source cleanup to remove the destination. Remove such a link before upgrading.

## [0.2.1] - 2026-10-25

### Changed

- Use `io.github.shengyy.orbitswitch` as the bundle identifier, `orbitswitch` as the Google
  credential-store service, and `OrbitSwitch` as the Windows login-item name.

### Upgrade

- This version changed the account storage namespace without transferring existing data. Upgrade to
  0.2.2 or later to recover the saved accounts. Keep the earlier account data and credential-store
  entries until that upgrade finishes. Unrelated old logs, caches and Windows Run entries can be
  removed manually after closing any older app instance.

## [0.2.0] - 2026-10-25

### Added

- Gemini / ChatGPT / Claude tabs with independent accounts and current-client state.
- Codex and Claude subscription sign-in, current-account import, plan/quota adapters and confirmed
  switching. Claude Desktop pairs with Claude Code by verified account and workspace identity.
- Native credential rollback and identity checks, stale-quota labels, model scopes and additional
  limit durations. Active clients retain ownership of their token refresh.
- Codex quota windows follow the provider response, including weekly-only accounts. Only comparable
  windows participate in account recommendations; the website demo follows the same rule.
- Bilingual website with an interactive fictional three-platform demo and release download resolver.

### Changed

- Three-segment rotary selector icon across the app, tray, website and installers.

### Manual cleanup

- If the app crashes during an isolated Codex/Claude login, close that login process and remove its
  `orbitswitch-login-*` directory in the OS temporary folder (plus the matching temporary
  `Claude Code-credentials-<hash>` keychain entry on macOS, if created).

### Verification scope

- macOS and Windows CI passed. Installed-client identity and quota reads, including Claude Desktop
  binding, were verified on macOS. Real Codex/Claude switching, browser enrollment, token renewal
  and native Windows behavior remain **not verified**. See [docs/status.md](docs/status.md).

## [0.1.8] - 2026-10-16

### Fixed

- Restore missing Gemini quotas by sending the installed Antigravity version in Cloud Code requests
  and re-reading it on each refresh.

## [0.1.7] - 2026-10-13

### Fixed

- Refresh the subscription badge even when the quota request fails, so an expired subscription
  updates from Pro to Free.

## [0.1.6] - 2026-10-06

### Fixed

- Clip the macOS popover content inside its native Liquid Glass container.

### Changed

- Highlight the whole account card on hover or keyboard focus and move `⋯` to the top-right row.

## [0.1.5] - 2026-10-06

### Fixed

- Disable the extra macOS window shadow outside the Liquid Glass corners.

## [0.1.4] - 2026-10-04

### Added

- Signed app updates checked at startup, daily and from the app menu.

## [0.1.3] - 2026-10-04

### Fixed

- Prevent account tags and action controls from overlapping on account cards.

## [0.1.2] - 2026-10-03

### Fixed

- Retain native menu item resources so click handlers stay active in Tauri 2.12.
- Copy Email writes through the system clipboard plugin.
- Ad-hoc sign macOS bundles with a stable bundle identifier so Open at Login survives updates.

### Added

- Website link in the `⋯` menu.

## [0.1.1] - 2026-10-03

### Changed

- Register Open at Login through SMAppService on macOS.
- Responsive website layout and higher-density screenshots.

## [0.1.0] - 2026-10-03

### Added

- macOS 26+ Liquid Glass menu bar popover and Windows tray window.
- Quota meters, reset times and *Most left* recommendation.
- Browser OAuth sign-in with PKCE and automatic adoption of the active Antigravity account.
- Confirmed switching with process shutdown, credential verification and rollback on failure.
- Restart and quit controls, Open at Login, logs, and English / Simplified Chinese UI.
