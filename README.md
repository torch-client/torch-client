# Torch Client

[Torch](https://torchclient.com) is a Minecraft client rebuilt from the ground up in Rust. No JVM, a third of the memory, and twice the frame performance of the vanilla Java client.

**Supported versions:** `26.2`, `26.1.1`, and `1.21.11`. One build joins all of them; there is no separate install per version.

> [!WARNING]
> Torch is in early development. Some features are missing and things will break. [Report a bug or suggest a feature](https://github.com/torch-client/torch-client/issues/new/choose), or join [the Discord server](https://discord.gg/qqXSHEYXaq) or the [Matrix community](https://matrix.to/#/#torch-client:matrix.org).


<img width="960" height="526" alt="preview" src="https://github.com/user-attachments/assets/7139ff66-3257-4841-b810-75796659f7b3" />


<details>
<summary><b>Android Preview</b></summary>
<img width="960" height="432" alt="mobile-controls" src="https://github.com/user-attachments/assets/fc6ec618-e4f8-4917-8880-bf1769e4d1be" />

</details>

Measured on 26.1.1 at a 32 chunk render distance (tested on `[CPU / GPU]`). Results vary by system.

| | Torch | Java client |
| --- | --- | --- |
| Frame rate | 400 FPS | 180 FPS |
| Memory usage | 700 MB | 2.3 GB |
| Startup time | ~1 s | ~4 s |

## Download

Builds for Linux, Android, and Windows are on the [releases page](https://github.com/torch-client/torch-client/releases).

* **Web / HTML release:** Play directly in your browser at [torchclient.com](https://torchclient.com).
* **Accounts & servers:** Supports `[Microsoft accounts / offline mode — update as applicable]` on standard multiplayer servers.
* **Prebuilt features:** Standard release builds include `[list default enabled features, e.g., audio, shader support, Modrinth explorer, and Lua mods]`; download a `clickgui` build if you want the ClickGUI enabled.

Torch for Android is available on F-Droid. (GitHub updates faster than F-Droid.)

<a href="https://f-droid.org/packages/com.torchclient.game/"><img src="https://f-droid.org/badge/get-it-on.png" alt="Get it on F-Droid" height="80"></a>

<details>
<summary><strong>iOS user instructions</strong></summary>

How to install Torch Client on iOS:
1. Open Safari and go to [torchclient.com/playmobile](https://torchclient.com/playmobile) (this won't work inside in-app browsers like Discord or Reddit).
2. Tap the Share icon (the square with an arrow pointing up) at the bottom of the screen.
3. Scroll down and tap Add to Home Screen.
4. Tap Add in the top-right corner.
5. Launch Torch Client from your Home Screen to play in fullscreen.

</details>

## Build from source

```sh
git clone https://github.com/torch-client/torch-client.git
cd torch-client
cargo build --release --features click_gui,shader_support,audio,explore_modrinth,lua_mods,tutorial,seed_cracker
```

See [CONTRIBUTING.md](.github/CONTRIBUTING.md#feature-system) to find out more about the project's Cargo features.

[Suggest a feature](https://github.com/torch-client/torch-client/issues/new/choose).

## Linux persistence

If `XDG_CONFIG_HOME` exists, it will save there; otherwise, override the `MC_CLIENT_CONFIG_DIR` env var (default value `/tmp/torch-client`) to properly persist in a folder.

## FAQ

<details>
<summary>How do I enable shaders?</summary>

Go to:

`Video Settings -> Shaders -> Toggle On`

</details>

<details>
<summary>Why can't I use the ClickGUI?</summary>

Make sure you downloaded a release with `clickgui` in the file name. Builds without it do not include the ClickGUI.

</details>

<details>
<summary>Edit HUD or mobile controls</summary>
Go into `Options -> Manage Storage -> restart tutorial` or on mobile:<br>
  `Options -> Controls -> Edit control layout`
</details>

<details>
<summary>Asset issues</summary>
Go into `Options -> Manage Storage -> Reinstall Missing Assets` or import assets (generate full asset importable package on the website) if on HTML release.
</details>

<details>
<summary>How to use Litematica?</summary>
ClickGUI -> mods at the top<br>
Press explore mods<br>
Install "litematica"<br>
Go to "Modules"<br>
Enable "Litematica" module<br>
Press Open, next to menu while in a world<br>
Click load...<br>
Load `.schem` or `.litematica` model and it will render into the world<br>
</details>

<details>
<summary>How to do X with HUD (e.g., remove coordinates)?</summary>
Press Escape -> Options -> Edit HUD...<br>
Drag and right click element to open delete menu<br>
</details>

## Star History

[![Star History Chart](https://api.star-history.com/chart?repos=torch-client/torch-client&type=date&legend=top-left)](https://www.star-history.com/?repos=torch-client%2Ftorch-client&type=date&legend=top-left)

## License

[GNU Affero General Public License v3.0 or later](LICENSE)

All of Torch's own code is under the AGPL, including its [changes to the crates in `vendor/`](vendor/LICENSE-torch-changes.md).

These notices cover only the third-party code named beside them:

| Code | Notice |
| --- | --- |
| upstream azalea, in `vendor/azalea` | [MIT](vendor/azalea/LICENSE.md) |
| upstream bevy_camera, in `vendor/bevy_camera` | [MIT](vendor/bevy_camera/LICENSE-MIT) or [Apache-2.0](vendor/bevy_camera/LICENSE-APACHE) |
| upstream mlua and mlua-sys, in `vendor/mlua` and `vendor/mlua-sys` | [MIT](vendor/mlua/LICENSE) |
| upstream Luau, in `vendor/mlua-sys/luau` | [MIT](vendor/mlua-sys/luau/LICENSE) |
| upstream simdnbt, in `vendor/simdnbt` | [MIT](vendor/simdnbt/LICENSE) |
| AMD FSR 1, in `src/gui/fsr.wgsl` only | [MIT](src/gui/LICENSE-fsr) |
| `src/modules/extra_hud/warn.png` only | [MIT](src/modules/extra_hud/LICENSE-armor-hud) |

Torch is not affiliated with Mojang Studios or Microsoft. Torch does not distribute Mojang's assets; all are downloaded at runtime.
