# AgyFlip · Antigravity 桌面版

[English](README.en.md) · [历史版本](https://github.com/maycomayko/agyflip/releases) · [从源码构建](docs/release.md) · [兼容与验证记录](docs/status.md)

> [!IMPORTANT]
> **AgyFlip 已停止维护，最后发布的版本为 [v0.4.5](https://github.com/maycomayko/agyflip/releases/tag/v0.4.5)。**
>
> Antigravity 多次调整登录流程和凭据存储方式，AgyFlip 也需要反复适配和测试。我只偶尔换号，手动登录比单独维护一个切号工具更省心。
>
> 建议直接在 Antigravity 桌面端退出当前账号，再登录另一个账号。源码和历史版本保留供参考，今后不再发布更新。

## 历史版本说明

一个轻量的菜单栏和系统托盘工具，用来切换 Antigravity 桌面端账号。

<picture><source media="(prefers-color-scheme: dark)" srcset="assets/screenshots/hero-zh-dark.png"><img src="assets/screenshots/hero-zh-light.png" width="460" alt="AgyFlip 默认界面，使用两个虚构账号"></picture>

- **切换账号。** 自动识别当前登录。在浏览器授权第二个账号后，点账号卡片即可切换并重新打开桌面端。
  使用统一登录时，请先在桌面端登录个人 Google 账号。切换后，本机 CLI 和 IDE 扩展可能同步换号。
  如果提示登录凭据不一致，请先在 Antigravity 中核对账号，必要时重新登录。
- **按需查看套餐和额度。** 默认关闭。通过 **⋯ → 显示套餐和额度** 阅读并确认账号风险后，才会调用 Google 内部接口查询。
- **设置网络。** 从 **··· → 网络设置** 选择跟随系统网络或使用本机 HTTP 代理，保存前可以测试连接。
- **检查更新。** 通过 **⋯ → 检查更新…** 查询 GitHub 上的新版本并安装签名更新。AgyFlip 可以[和 OrbitSwitch 同时安装](docs/release.md#running-alongside-orbitswitch)。

在 macOS 上实测 Antigravity 2.35.2，Free 和 Pro 双向切换后，本机项目仍在，旧会话可以继续聊，已安装的插件可以使用。两个方向都出现了 Antigravity 的引导弹窗，点击「继续」即可回到工作区。[验证详情](docs/status.md#installed-client-verification-macos)

历史版本提供 Apple Silicon 版 macOS 26+ 和 Windows 10/11 x64 的安装包。Windows 实机切号未经验证。Antigravity 各版本的验证范围见[验证记录](docs/status.md)。

[MIT](LICENSE) · 基于 [OrbitSwitch](https://github.com/shengyy/orbitswitch) 的桌面专用 fork。
