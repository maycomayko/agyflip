# Product

AgyFlip is a macOS menu bar and Windows tray utility to switch between the user's own
Antigravity subscriptions and view their coding quotas. See [design](docs/design.md) and
[verified scope](docs/status.md).

- Detect the active Antigravity sign-in, and add another account through Google browser sign-in.
  Removing a saved account only removes it from AgyFlip.
- Switch manually. Before closing Antigravity or its related processes, show a confirmation.
  Verify the target, save the outgoing sign-in, write and read back the active credential store,
  and reopen the official desktop app.
- Restore the prior credential copies if a write or readback fails. A rollback failure leaves the
  client closed. A launch failure after a verified write reports that the account changed.
- Ask for explicit opt-in before querying plans and quota. When enabled, show reported quota
  windows and reset times, and mark the last good quota as stale after a transient failure.
  Mark reauthorization when Google revokes a grant.
- Support macOS 26+ on Apple Silicon and Windows 10/11 x64. Check for updates on demand.
  Install signed updates from this fork after confirmation, using the app's network settings.

This fork only manages Antigravity. It has no model proxy, relay, account pool, automatic rotation,
or server.
