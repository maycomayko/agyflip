# Status

Platform support and feature verification scope. The external client contract lives in [antigravity-integration.md](antigravity-integration.md).
Update this page in the same PR whenever verification scope changes.

## Platforms

| | macOS 26+ | Windows 10/11 x64 |
|---|---|---|
| Build target and CI configuration | Yes | Yes |
| Installer | Native architecture `.app`, ad-hoc signed | NSIS `-setup.exe`, unsigned |
| Account switching verified with real accounts | Yes (macOS 27) | **Not verified** ([Windows checks](#installed-client-inspection-windows)) |

**AgyFlip native sign-in adoption (macOS, Antigravity 2.35.2)**. On the first launch, the system-network request for Google profile data failed. After configuring AgyFlip's own loopback HTTP proxy and reopening it, the app matched the active Antigravity sign-in and saved one account in its own registry. The previous OrbitSwitch installation and registry passed a before-and-after hash check.

## AgyFlip coexistence

- A registry test uses separate AgyFlip, OrbitSwitch and AgyOrbit directories. It checks that
  AgyFlip starts with its own defaults and that changes leave the other accounts and preferences
  byte-for-byte intact. Simultaneous operation with an installed upstream app remains
  unverified on macOS and Windows.

## AgyFlip updater verification

- **macOS arm64 (27.2.1)**: an isolated test build installed under `/Applications` updated
  from 0.4.2 to 0.4.3 and relaunched as a new process. The test called the native update
  commands against a loopback HTTPS feed through the configured local HTTP proxy. A corrupted
  package was rejected before installation. The verified package replaced the app, and the
  synthetic account registry and network settings kept their original hashes. This test used
  a test signing identity and feed. The public GitHub Release path remains unverified.
- **Windows x64**: build configuration targets the existing NSIS installer. In-app installation
  and relaunch on Windows are not yet verified.

## Installed-client verification (macOS)

- **Antigravity 2.40.1, macOS 27.2.1**. A read-only check located the app, main process,
  helpers and language server. The legacy lookup returned no session. The unified Keychain
  entry decoded and round-tripped in memory, and the session marker was empty. Isolated
  tests cover switching both ways, concurrent changes and rollback. Actual switching,
  plugin and conversation continuity, and live quota queries on this version remain
  **not verified**.

- **OrbitSwitch storage upgrade** (0.2.1 → 0.2.2, macOS 27):
  - Combined earlier and current data into 14 saved accounts across all three providers, copied
    missing Antigravity grants, retained the current grant, and consumed the old registry and vault
    entries after verification.
  - A second launch retained the identical registry and did not repeat the transfer. Official-client
    credential files and the running desktop-client processes remained unchanged.
- **Antigravity** (2.19.1, 2.22.0, 2.23.1, 2.26.0 on macOS 27):
  - OAuth client discovery, browser sign-in, adopting the active IDE sign-in, and repeated confirmed
    switches with Antigravity reopening on the target account.
  - Installed-version `User-Agent` discovery from `Resources/app.asar`, returning both Gemini and
    Claude/GPT quota groups across Pro and Ultra accounts.
  - Read-only quota and plan probes on 2.34.0 (macOS 27.2.1) returned a shared Gemini group and
    a separate Claude/GPT group, each with a five-hour and weekly window, for the tested Pro
    and Ultra accounts.
  - On 2.32.2 (macOS 27.2.1), the identity resolver used Google UserInfo for a live credential
    without usable ID-token claims. The same access token returned the account's plan and quota.
    Switching such a session in the installed app remains **not verified**.
  - On 2.35.2 (macOS 27.2.1), a read-only probe resolved the bundled version and decoded the
    native personal sign-in, which can include an account email without a raw ID token.
  - On that installation, the user added a second Google account through OrbitSwitch. The
    existing Free account remained current, and the added Pro account showed five-hour and
    weekly windows for both the Gemini and shared quota pools.
  - On that installation, the user tested Free → Pro → Free through OrbitSwitch.
    Existing local projects, conversations, and installed global plugins remained visible
    after both switches. The user also confirmed that they could continue an existing conversation
    and use installed plugins after switching. Antigravity showed an onboarding prompt in both
    directions, and clicking **Continue** returned to the workspace. Whether the prompt recurs
    on later switches remains **unverified**.
  - With plan and quota display enabled, the fork skips quota queries for confirmed Free accounts
    while continuing to refresh their plans. Network settings can use system networking or an
    optional local HTTP proxy.
  - Native menus, clipboard copy and Open at Login through SMAppService.
  - The original OAuth request reaches Google's sign-in form in a fresh Chrome 156.0.8078.48
    incognito context on macOS 27.0.1. Completing private-window account enrollment remains
    **not verified**.

## Installed-client inspection (Windows)

- **Antigravity Desktop 2.40.1, Windows x64**. AgyFlip located the installed desktop app and
  read its version from `app.asar` while it was closed. An offline harness ran 21 checks in an
  interactive Windows session. Two synthetic accounts switched both ways in an isolated
  Windows Credential Manager entry. A corrupt write triggered rollback. The test removed
  the entry and verified its absence.
- Two launches of a test window exercised process detection, delayed helper startup and
  shutdown. Both windows acknowledged `WM_CLOSE`. Background session 0 could not deliver
  the same close request. Process disappearance alone can also mean the test timer expired.
  The real desktop client was never launched in these checks. Native credential layout,
  Google authorization and an end-to-end account switch remain **not verified** on Windows.
- Antigravity Desktop 2.35.2 on Windows reached the sign-in screen. Its running executable
  path used the lowercase `%LOCALAPPDATA%\Programs\antigravity` directory. OrbitSwitch 0.4.1
  assumed the directory spelling `Antigravity` when comparing paths. Account switching remains
  **not verified** on a Windows installation.

## Synthetic and loopback verification

- **Unified sign-in storage**. Isolated tests use fictional accounts, temporary files and
  a simulated keyring. They cover keyring-only, file-only and mirrored sessions, timeout
  hints, conflicting credentials, concurrent changes, rollback and startup checks.
  The Windows x64 storage modules passed an isolated cross-target type check. File-based
  switching with the native desktop app, including 2.42.0, remains **not verified** on
  both platforms.

- **Antigravity quota**: the loopback check uses the current installed hub identity. Synthetic
  cases cover reset times, distinguishing empty groups from exhausted windows, and preserving
  additional reported groups outside account rankings.
- **Antigravity identity**: synthetic coverage verifies missing or unreadable ID tokens, the
  ID-token fallback, rejection of an unresolved identity, retrying a failed fingerprint write,
  writing the verified email without an ID token, and restoring different keyring and fallback
  states when readback fails.
- **Account storage upgrades**: merging earlier and current registries, retaining current grants and
  desktop bindings, honoring explicit native-account removals, original Google-only metadata,
  malformed/unsupported source rejection, missing grants, failed token writes/readback, failed
  registry publication, credential-read failure, source grant rotation, interrupted cleanup, and
  repeated startup without account resurrection. Linked source/destination directories are rejected
  before any transfer or cleanup.
- **Antigravity browser enrollment**: the original authorization URL preserves callback and state;
  loopback callbacks require matching state and no browser cookies. The waiting sheet's copy action
  has preparation, success and retry states. Real private-window Google sign-in remains **not verified**.
## Known limitations

Accepted limitations are tracked under
[`deferred`](https://github.com/maycomayko/agyflip/issues?q=is%3Aissue+is%3Aopen+label%3Adeferred).
