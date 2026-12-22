# Antigravity integration

External contracts for Google Antigravity: credentials, OAuth, Cloud Code APIs and processes. Adapter
internals live in [architecture.md](architecture.md); read-only verification commands live in
[CONTRIBUTING.md](../CONTRIBUTING.md#read-only-checks-against-installed-clients).

| Contract | Verified on | Owner module |
|---|---|---|
| Signed-in credential storage | 2.19.1–2.26.0, 2.32.2 and read-only on 2.35.2 and 2.40.1, macOS 27 | `antigravity/live.rs` |
| Credential bundle format | 2.19.1–2.26.0, 2.32.2 and read-only on 2.35.2 and 2.40.1, macOS 27 | `antigravity/credential.rs` |
| OAuth client and scopes | 2.19.1–2.26.0, macOS 27 | `antigravity/oauth_client.rs`, `google/oauth.rs` |
| Installed version in `app.asar` | 2.23.1–2.26.0, 2.32.2, 2.34.0, 2.35.2 and 2.40.1, macOS 27 | `antigravity/version.rs` |
| Quota and plan endpoints | 2.19.1–2.26.0, 2.32.2 and 2.34.0, macOS 27 | `google/cloudcode.rs` |
| Processes holding the credential | 2.19.1–2.26.0, macOS 27 | `antigravity/process.rs` |
| Windows x64 | 2.40.1 installation discovery and version read. [Synthetic checks](status.md#installed-client-inspection-windows) cover process handling and isolated credential writes. Native sign-in remains **not verified**. | same modules |

## Signed-in credential

Google documents [shared authentication](https://antigravity.google/docs/install/) across the
desktop app, CLI and IDE extensions. AgyFlip uses the system credential store under service
`gemini`. macOS Keychain values use `go-keyring-base64:<base64-json>`. The Windows adapter
expects raw UTF-8 JSON at `gemini:<account>` (**not verified**).

- **Unified** uses account `antigravity-unified` and may also have a raw JSON file at
  `~/.gemini/jetski-standalone-oauth-token-unified`. AgyFlip requires the native
  `~/.gemini/antigravity-unified-session` marker before accepting the file. It leaves
  markers untouched and updates only existing stores. A missing keyring entry permits
  file-only operation. A keyring read error stops the switch.
  - When both copies exist, the writer ID and refresh token must match. Account IDs and
    emails must agree where present. Access tokens can differ after a refresh.
  - AgyFlip treats a `~/.gemini/cache/antigravity-keyring-unavailable` marker modified
    within the last hour as a hint to prefer the file. If only a keyring entry is present
    with that hint, it pauses switching. The marker alone cannot establish a session.
  - The unified key or session marker takes precedence over legacy credentials. With neither
    present, AgyFlip requires native sign-in on 2.40 and later to avoid adopting a stale
    legacy account. This version threshold is a precaution based on 2.40.1 observations.
    Native file selection and file-based switching remain **not verified**.
- **Legacy** uses account `antigravity`, with a fallback to raw JSON in
  `~/.gemini/jetski-standalone-oauth-token` (mode `0600`). A switch writes and verifies both
  copies and restores their previous contents or absence on failure.

## Credential bundle

```json
{
  "token": {
    "access_token": "…",
    "token_type": "Bearer",
    "refresh_token": "…",
    "expiry": "2026-10-03T17:52:30.076579+08:00"
  },
  "auth_method": "consumer",
  "id_token_email": "person@example.invalid"
}
```

- `token` matches `golang.org/x/oauth2.Token`. `expiry` uses RFC 3339 with the local offset.
- Unified personal sign-ins observed on 2.40.1 include `unified: true` and a nonempty
  `writer_id`. AgyFlip carries these two fields into the destination bundle. Native acceptance
  of the reused writer ID still needs verification.
- `auth_method` is `consumer` for personal Google accounts.
- Desktop 2.35.2 stores `id_token_email` for the signed-in personal account. AgyFlip populates
  it from the verified destination profile before closing the app.
- `id_token` is optional. AgyFlip resolves the account ID and profile from Google UserInfo
  using the bundle's access token, with usable ID-token claims as a fallback. Unknown fields are
  preserved on round-trip.

## OAuth client

- Consumer client ID: `1071006060591-tmhssin2h21lcre235vtolojh4g403ep.apps.googleusercontent.com`.
- Client secret: scanned at runtime from `Contents/Resources/bin/` (35-byte `GOCSPX-` candidates) and
  validated against `https://oauth2.googleapis.com/token` (`invalid_grant` identifies the matching
  secret; `invalid_client` rejects wrong candidates).
- Redirect URI: loopback `http://127.0.0.1:<ephemeral-port>/oauth-callback`.
- Scopes: `openid`, `email`, `profile`, and `cloud-platform`, `aicode`, `cclog`,
  `experimentsandconfigs` under `https://www.googleapis.com/auth/`.
- `prompt=select_account consent` forces account selection and issues a refresh token.

## Quota and plan

Base URL: `https://daily-cloudcode-pa.googleapis.com/v1internal` (`POST` with bearer token).

- **`User-Agent`**: `OrbitSwitch/<version> (antigravity/hub/<installed-version>)`, where
  `<installed-version>` is read from the root `package.json` inside `Resources/app.asar` on each
  refresh. The `hub/` form returns the Antigravity app's model groups. An unversioned or stale
  product token causes `:retrieveUserQuotaSummary` to omit the Gemini group. A request without
  the `antigravity` token returns HTTP 403.
- **`:retrieveUserQuotaSummary`** (`{}`): returns `groups[]` with `displayName`, `description`
  (`Models within this group: …`) and `buckets[]` (`window`: `5h` or `weekly`, `remainingFraction`,
  `resetTime`). Proto3 JSON omits `0`, so a bucket without `remainingFraction` is exhausted (`0.0`).
  The listed models in each group share that group's quota. `Gemini Models` and `Claude and GPT
  models` are the shared pools used for account recommendations. AgyFlip shows groups with at
  least one reported quota window. Other groups retain their reported name and windows. See
  [Antigravity plans](https://antigravity.google/docs/plans#baseline-quota) for model eligibility
  and shared quota by tier.
- **`:loadCodeAssist`** (`{"metadata":{"ideType":"ANTIGRAVITY"}}`): returns `paidTier` and
  `currentTier`. `paidTier` takes precedence (`ultra` → Ultra, `pro` → Pro, `free-tier` or absent →
  Free). Plan and quota responses are handled independently so an expired subscription updates to
  `Free` even when `:retrieveUserQuotaSummary` returns HTTP 403.

## Processes

AgyFlip waits for the processes in the selected desktop installation before rewriting its sign-in:

- `Antigravity.app/Contents/MacOS/Antigravity` (Windows: `Antigravity.exe`)
- Electron helpers and `Contents/Resources/bin/language_server` under the install root

AgyFlip leaves onboarding preferences under the control of the desktop app.
