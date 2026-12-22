# AgyFlip for Antigravity Desktop

[简体中文](README.md) · [Past releases](https://github.com/maycomayko/agyflip/releases) · [Build from source](docs/release.md) · [Compatibility](docs/status.md)

> [!IMPORTANT]
> **AgyFlip is no longer maintained. [v0.4.5](https://github.com/maycomayko/agyflip/releases/tag/v0.4.5) was the final release.**
>
> Antigravity has changed its sign-in flow and credential storage several times. Each change required more development and testing. I switch accounts only occasionally, so the time I save no longer justifies maintaining a separate tool.
>
> I recommend signing out of Antigravity Desktop and signing back in with the other account. The source and past releases remain available for reference. There will be no further updates.

## About the archived app

A lightweight menu bar and tray app for switching between your Google accounts in Antigravity Desktop.

<picture><source media="(prefers-color-scheme: dark)" srcset="assets/screenshots/hero-dark.png"><img src="assets/screenshots/hero-light.png" width="460" alt="AgyFlip with two demo accounts and quota display off"></picture>

- **Switch accounts.** AgyFlip detects the current sign-in. Add a second account in your browser, then select it to switch and reopen the desktop app.
  For unified sign-in, first sign in with a personal Google account in the desktop app. Local CLI and IDE extensions may switch accounts too.
  If the saved sign-ins disagree, check the account in Antigravity and sign in again if needed.
- **Optional plans and quota.** Off by default. **⋯ → Show plans and quota** explains the account risk and asks for confirmation before it starts checking via internal Google APIs.
- **Set the network route.** In **⋯ → Network settings**, use system networking or a local HTTP proxy. Test the connection before saving.
- **Check for updates.** Choose **⋯ → Check for Updates…** to check GitHub Releases and install a signed update. You can [keep OrbitSwitch installed alongside AgyFlip](docs/release.md#running-alongside-orbitswitch).

On macOS with Antigravity 2.35.2, switching between Free and Pro preserved local projects, and testing confirmed that existing conversations could continue and installed plugins could be used. Antigravity showed an onboarding prompt in both directions. Click **Continue** to return to the workspace. [Verification details](docs/status.md#installed-client-verification-macos)

Release downloads cover macOS 26+ on Apple Silicon and Windows 10/11 x64. Windows account switching on a real Antigravity installation is unverified. See [the verification record](docs/status.md) for Antigravity version coverage.

[MIT](LICENSE) · A desktop-only fork of [OrbitSwitch](https://github.com/shengyy/orbitswitch).
