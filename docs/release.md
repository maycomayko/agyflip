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

Keep a dedicated signing key on a trusted release machine. Generate it with
`bun tauri signer generate --write-keys <private-key-path>` and store it securely. Set the
repository variable `TAURI_UPDATER_PUBLIC_KEY` to the generated public key. The private key
stays on the release machine. Keep the same key across releases so installed apps can verify
future updates.

1. Set the version in `src-tauri/Cargo.toml`, update the lockfile and add the matching changelog
   section. Merge the release commit to `main`.
2. Run the **Release** workflow from `main` with that version. After both platform jobs pass,
   download the Apple Silicon DMG and Windows x64 NSIS installer from the draft.
3. On a Mac, verify the application in the DMG and archive the `AgyFlip.app` directory as
   `AgyFlip.app.tar.gz`. Sign this archive and the Windows `-setup.exe` locally with
   `bun tauri signer sign --private-key-path <private-key-path> --app-version <version> <artifact>`.
4. Upload the archive and both `.sig` files. Add a Tauri `latest.json` with the release version
   and the asset URLs and signature contents for `darwin-aarch64` and `windows-x86_64`.
   Verify the archives, signatures and manifest before publishing the draft as the latest release.
   Record the scope of installation, relaunch and update tests in [the verification record](status.md).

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
