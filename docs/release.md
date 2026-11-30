# Build and package

AgyFlip builds locally with Bun, the pinned Rust toolchain, and the Tauri platform prerequisites
listed in [CONTRIBUTING.md](../CONTRIBUTING.md). Local builds support account switching.
Signed release builds also support on-demand updates from this fork's GitHub Releases.

```sh
bun install --frozen-lockfile
bun tauri build --bundles app
```

On macOS the native-architecture bundle is produced under `src-tauri/target/release/bundle/macos/`.
Verify it with `codesign --verify --deep --strict` and verify the executable architecture with
`lipo -archs`. Local bundles are ad-hoc signed and are not notarized. For Windows use
`bun tauri build --bundles nsis` on Windows.

The source version is defined in `src-tauri/Cargo.toml`. AgyFlip uses the bundle identifier
`io.github.maycomayko.agyflip` for its own installations and updates.

## Signed update releases

The release workflow runs in `maycomayko/agyflip`, which hosts the update endpoint embedded
in the app.

Generate one release signing key with `bun tauri signer generate --write-keys <private-key-path>`.
Store the private key and its password in a secure backup. Set the repository variable
`TAURI_UPDATER_PUBLIC_KEY` to the contents of the generated public key, and the Actions secret
`TAURI_SIGNING_PRIVATE_KEY` to the contents of the private key. Set
`TAURI_SIGNING_PRIVATE_KEY_PASSWORD` as an Actions secret if the key is password-protected.
Keep this signing identity across releases so existing installations can verify newer packages.

1. Set the version in `src-tauri/Cargo.toml`, update the lockfile and add the matching changelog
   section. Merge the release commit to `main`.
2. Run the **Release** workflow from `main` with that version. It creates a draft with the Apple
   Silicon DMG, the Windows x64 NSIS installer, signed update artifacts and `latest.json`.
3. Wait for **Verify draft update manifest** before publishing the draft. GitHub serves the
   manifest from the latest stable release. Keep the draft private until both platform jobs
   and the manifest check pass.
4. Record the coverage of installation, relaunch and update testing in [the verification record](status.md).

The updater key is separate from the macOS app's ad-hoc code signature and any Windows installer
code signature.

## Running alongside OrbitSwitch

Install `AgyFlip.app` on macOS or run the AgyFlip installer on Windows. You can keep OrbitSwitch
installed. Each app has its own settings, saved account list, credential storage and login item.

AgyFlip starts with its own preferences. It can detect the current Antigravity Desktop sign-in.
Use **Add account** to authorize additional accounts and **Network settings** to configure a
local proxy. You can install later AgyFlip releases from **Check for Updates…**.

Both utilities act on the same Antigravity Desktop installation. If either utility switches the
active Antigravity account, the desktop app uses that account for the next session.
