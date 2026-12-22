# Security

The Antigravity-only fork manages the user's own Google subscription sign-ins.

| Data | Location |
|---|---|
| Saved refresh tokens | OS credential store under service `agyflip`, keyed by Google account ID |
| Account labels, plans, fingerprints and usage opt-in | `accounts.json` under app ID `io.github.maycomayko.agyflip` |
| App proxy preferences | `network.json` in the same AgyFlip app data directory |
| Quota results and short-lived access tokens | Memory |
| Live Antigravity credentials | [Native credential storage](docs/antigravity-integration.md#signed-in-credential), written on confirmed switch |
| Diagnostic logs | OS application log directory |

AgyFlip manages its own registry, app preferences and saved credentials in the Rust backend.
The active sign-in belongs to Antigravity Desktop. A unified sign-in may already include
a plaintext JSON file. AgyFlip updates that file only when it exists and the sign-in can
be confirmed. It never adds a plaintext copy to a keyring-only unified session.

The app uses Google's OAuth and profile endpoints. The optional plan and quota display calls
Antigravity's internal endpoints only after the user enables it and confirms the risk notice.
The Google HTTP client refuses redirects, and the browser handles user authorization.
The updater contacts this fork's GitHub Releases on demand without sending account data.
It verifies the package signature and its signed version before installing.

See the [architecture](docs/architecture.md) for account switching and local storage. Report security
issues through [GitHub](https://github.com/maycomayko/agyflip/security/advisories/new).
