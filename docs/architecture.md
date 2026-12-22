# Architecture

Code map, data flow, switch sequences and persistence mechanisms. External contracts live in
[antigravity-integration.md](antigravity-integration.md); data inventory lives in [SECURITY.md](../SECURITY.md).

AgyFlip is a [Tauri 2](https://tauri.app) app: Rust executes all side effects and React renders
the backend snapshot, derives presentation state and requests operations through commands and plugins.

## Data flow

```text
 tray click ─▶ shell (popover / window) ─▶ React UI
                                            │  invoke(command)        ▲ "agyflip://snapshot"
                                            ▼                         │
                                  commands.rs ─▶ accounts / switcher / quota / scheduler
                                                 │
                                                 ▼
                                     Antigravity / Google / vault / registry
```

`Orbit` (`state.rs`) holds the backend state and emits a full `Snapshot` (`model.rs`) on every update.
The frontend never holds tokens or cookies; it keeps dialog state and derives account ordering, quota
severity and recommendations from the snapshot.

## Backend modules (`src-tauri/src`)

| Module | Owns |
|---|---|
| `main.rs` / `lib.rs` | Entry point, plugin wiring, startup and command registration |
| `commands.rs` | Tauri command handlers |
| `state.rs` | Shared `Orbit` state, snapshot emission, operation lock, token minting |
| `model.rs` | Frontend snapshot types (`AccountView`, `ClientStatus`, `QuotaState`, `Operation`) |
| `provider.rs` | Legacy registry tags, retained for backward compatibility |
| `accounts.rs` | Antigravity browser sign-in, removal and live sign-in adoption |
| `switcher.rs` | Antigravity account switch, stop and restart |
| `transaction.rs` | Shared rollback handling for client credential writes |
| `quota.rs` | Concurrent quota and plan refresh |
| `scheduler.rs` | 5-minute sign-in sync and opt-in quota refresh |
| `autostart.rs` | Open at Login (SMAppService on macOS, Run key on Windows) |
| `registry.rs` | Account metadata and fingerprints in `accounts.json` |
| `vault.rs` | Antigravity refresh tokens in the OS credential store |
| `tokens.rs` | In-memory access-token cache |
| `secret_store/` | macOS Keychain (`/usr/bin/security`) and Windows Credential Manager primitives |
| `antigravity/` | Antigravity installation, `app.asar` version reader, OAuth client discovery, credential bundle, live store and processes |
| `google/` | Google OAuth (PKCE), loopback callback server and Cloud Code client |
| `shell.rs` / `tray.rs` | Popover / tray window and tray icon |
| `error.rs` | Serializable error codes localized by the frontend |
| `system_tests.rs` | Opt-in read-only checks against installed Antigravity (`--ignored`) |

## Frontend (`src`)

| Path | Owns |
|---|---|
| `main.tsx` | React root and shared stylesheets |
| `types.ts` | TypeScript mirror of `model.rs` |
| `ipc.ts` | Command and event names |
| `app.tsx` / `app.css` | Panel composition, dialog routing and account ordering |
| `menus.ts` | Native context menus and clipboard / URL actions |
| `quota.ts` | Quota severity, usable share and *Most left* recommendation |
| `client.ts` | Antigravity client labels |
| `i18n.ts` / `format.ts` | English / Simplified Chinese copy and time / percentage formatting |
| `hooks/` | Snapshot subscription, macOS popover auto-sizing and relative-time ticker |
| `components/` | UI components, icons and styles (`sheet.css` shared across sheets) |
| `styles/` | Design tokens and base styles |

## Operations and concurrency

One user operation runs at a time (`Orbit::begin` returns `Busy` otherwise): `adding`,
`removing`, `switching` (with step progress), `stopping` or `restarting`. A shared async
`sync_lock` serializes live-credential sync, quota/token refresh and switches so a background refresh
cannot race an active switch. Client installation and process checks run outside the snapshot mutex.

During Gemini browser sign-in, Rust retains the original OAuth URL with the pending cancellation
sender. The waiting sheet receives only link availability; its copy command writes the original URL
to the system clipboard in Rust. The URL is retired on callback, cancellation, timeout or operation
failure. A default-browser launch failure keeps the copy action available.

### Antigravity switch sequence

1. In **Preparing**, check the [active storage layout](antigravity-integration.md#signed-in-credential),
   redeem the target account's refresh token and confirm its Google account ID.
   On `invalid_grant`, mark the target account `Reauth` and end the operation.
2. Resolve the outgoing live identity and save its refresh token to `vault.rs` when it matches a
   saved account.
3. **Closing** rechecks the unified session after the network requests, then requests desktop
   exit and waits for the selected installation’s bundled processes.
   If they remain running after 8 s, ask the user to close the desktop app before changing credentials.
4. **Writing** rechecks the outgoing session after shutdown. A changed layout, writer or refresh
   token aborts the write. The file adapter stages a temporary file in the same directory,
   rechecks the original and replaces it atomically. Each store is read back, including
   expected absence. On error, restore modified copies while preserving concurrent sign-ins.
   A failed rollback keeps the desktop app closed.
5. **Launching** reopens Antigravity. For unified sessions wait for the bundled language server
   and main process, then compare two snapshots 500 ms apart. Verify every selected copy
   against the target, including any email and ID-token claims. A mismatch leaves the active
   account unconfirmed. There is no automatic rollback after reopening.

## Persistence

- AgyFlip stores accounts and preferences under app ID `io.github.maycomayko.agyflip`.
  Tauri also uses this ID for its WebView data and single-instance lock. The OrbitSwitch and
  AgyOrbit stores are outside this namespace.
- `registry.rs` atomically writes `accounts.json` via a temporary file rename. The Antigravity
  refresh-token fingerprint prevents re-adopting a removed account until the native client signs
  into a different session.
- `vault.rs` stores Antigravity refresh tokens under service `agyflip`. On macOS,
  `secret_store/macos.rs` uses `/usr/bin/security` so items share the system tool's ACL with
  Antigravity's `go-keyring`.
