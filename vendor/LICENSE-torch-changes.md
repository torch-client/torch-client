# License of Torch's changes

Torch's changes to the crates in this directory are part of Torch Client and
are licensed under the GNU Affero General Public License, version 3 or later
(`LICENSE` at the top of the repository). They are not offered under the MIT or
Apache license of the crate they change.

The license file inside each crate covers only the upstream code its authors
wrote. Changes taken from upstream's own later commits or from other
contributors keep the license they came with.

| crate | upstream | upstream's license |
| --- | --- | --- |
| `azalea` | https://github.com/azalea-rs/azalea | `azalea/LICENSE.md` (MIT) |
| `bevy_camera` | bevy_camera 0.19.1 on crates.io | `bevy_camera/LICENSE-MIT` or `bevy_camera/LICENSE-APACHE` |
| `idna_adapter` | none, written for Torch to the interface of idna_adapter 1.2.2 | - |
| `mlua` | mlua 0.11.6 on crates.io | `mlua/LICENSE` (MIT) |
| `mlua-sys` | mlua-sys 0.10.0 on crates.io | `mlua/LICENSE` (MIT) |
| `mlua-sys/luau` | https://github.com/luau-lang/luau | `mlua-sys/luau/LICENSE` (MIT) |
| `simdnbt` | simdnbt 0.10.0 on crates.io | `simdnbt/LICENSE` (MIT) |

The unmodified upstream code is at those addresses; the difference from it is
what is Torch's.
