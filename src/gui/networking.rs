use crate::gui::options::{self, LAYOUT, SCROLLBAR_GAP, SCROLLBAR_W, draw_done, draw_title};
use crate::gui::painter::Painter;
use crate::gui::{GuiState, Screen, ScreenCtx};
use crate::lang::Key;
use crate::text::LINE_HEIGHT;

const TITLE: Key = Key::of("networking.title");
const MAX_W: f32 = 300.0;
const ENTRY_GAP: f32 = 6.0;
const HOST_RGB: u32 = 0xFFFFFF;
const REASON_RGB: u32 = 0xA0A0A0;

#[derive(Default)]
pub struct State {
    pub scroll: f32,
    drag: Option<f32>,
}

struct Entry {
    hosts: &'static [Host],
    reason: Key,
}

enum Host {
    Name(&'static str),
    Described(Key),
}

impl Host {
    fn text(&self) -> &'static str {
        match self {
            Host::Name(name) => name,
            Host::Described(key) => key.get(),
        }
    }
}

fn entries() -> Vec<Entry> {
    let mut out = Vec::new();

    out.push(Entry {
        hosts: const { &[Host::Described(Key::of("networking.host.server"))] },
        reason: Key::of("networking.server"),
    });

    #[cfg(voice_chat)]
    out.push(Entry {
        hosts: const { &[Host::Described(Key::of("networking.host.voice"))] },
        reason: Key::of("networking.voice"),
    });

    #[cfg(feature = "online_mode")]
    {
        out.push(Entry {
            hosts: const { &[Host::Name("login.live.com")] },
            reason: Key::of("networking.microsoft"),
        });
        out.push(Entry {
            hosts: const {
                &[
                    Host::Name("user.auth.xboxlive.com"),
                    Host::Name("xsts.auth.xboxlive.com"),
                ]
            },
            reason: Key::of("networking.xbox"),
        });
        out.push(Entry {
            hosts: const { &[Host::Name("api.minecraftservices.com")] },
            reason: Key::of("networking.minecraftservices"),
        });
        out.push(Entry {
            hosts: const { &[Host::Name("sessionserver.mojang.com")] },
            reason: Key::of("networking.sessionserver"),
        });
    }

    #[cfg(all(singleplayer, not(any(target_arch = "wasm32", target_os = "android"))))]
    out.push(Entry {
        hosts: const { &[Host::Name("sessionserver.mojang.com")] },
        reason: Key::of("networking.lan_session"),
    });

    #[cfg(all(feature = "skins", not(target_arch = "wasm32")))]
    out.push(Entry {
        hosts: const { &[Host::Name("textures.minecraft.net")] },
        reason: Key::of("networking.textures"),
    });

    #[cfg(feature = "asset_download")]
    {
        out.push(Entry {
            hosts: const { &[Host::Name("piston-meta.mojang.com")] },
            reason: Key::of("networking.piston_meta"),
        });
        out.push(Entry {
            hosts: const { &[Host::Name("piston-data.mojang.com")] },
            reason: Key::of("networking.piston_data"),
        });
        out.push(Entry {
            hosts: const { &[Host::Name("resources.download.minecraft.net")] },
            reason: Key::of("networking.resources"),
        });
    }

    #[cfg(all(target_arch = "wasm32", feature = "asset_download"))]
    out.push(Entry {
        hosts: const { &[Host::Name("getstuff.xpncvr.workers.dev")] },
        reason: Key::of("networking.asset_proxy"),
    });

    #[cfg(all(feature = "mobile_ui", feature = "asset_download"))]
    out.push(Entry {
        hosts: const { &[Host::Name("raw.githubusercontent.com")] },
        reason: Key::of("networking.bedrock_art"),
    });

    #[cfg(all(feature = "update_checker", not(target_arch = "wasm32")))]
    out.push(Entry {
        hosts: const { &[Host::Name("api.github.com")] },
        reason: Key::of("networking.update_check"),
    });

    #[cfg(self_update)]
    out.push(Entry {
        hosts: const { &[Host::Name("github.com")] },
        reason: Key::of("networking.self_update"),
    });

    #[cfg(explore_modrinth)]
    out.push(Entry {
        hosts: const {
            &[
                Host::Name("api.modrinth.com"),
                Host::Name("cdn.modrinth.com"),
            ]
        },
        reason: Key::of("networking.modrinth"),
    });

    #[cfg(feature = "lua_mods")]
    out.push(Entry {
        hosts: const { &[Host::Name("torchclient.com")] },
        reason: Key::of("networking.mods"),
    });

    #[cfg(target_arch = "wasm32")]
    {
        out.push(Entry {
            hosts: const {
                &[
                    Host::Name("anura.pro"),
                    Host::Name("proxier.xpncvr.workers.dev"),
                    Host::Name("wisp.mercurywork.shop"),
                ]
            },
            reason: Key::of("networking.proxies"),
        });
        out.push(Entry {
            hosts: const { &[Host::Name("cloudflare-dns.com")] },
            reason: Key::of("networking.dns"),
        });
    }

    #[cfg(all(target_arch = "wasm32", feature = "singleplayer"))]
    out.push(Entry {
        hosts: const { &[Host::Described(Key::of("networking.host.page"))] },
        reason: Key::of("networking.singleplayer"),
    });

    out.push(Entry {
        hosts: const { &[Host::Described(Key::of("networking.host.server_pack"))] },
        reason: Key::of("networking.server_pack"),
    });

    out
}

struct Line {
    text: &'static str,
    rgb: u32,
    gap: f32,
}

fn lines(p: &Painter, w: f32) -> Vec<Line> {
    let mut out = Vec::new();
    let mut ranges = Vec::new();
    for (i, entry) in entries().into_iter().enumerate() {
        for (h, host) in entry.hosts.iter().enumerate() {
            let gap = if i > 0 && h == 0 { ENTRY_GAP } else { 0.0 };
            out.push(Line {
                text: host.text(),
                rgb: HOST_RGB,
                gap,
            });
        }
        let reason = entry.reason.get();
        p.atlas.font.wrap_ranges(reason, w, &mut ranges);
        let byte = |c: usize| {
            reason
                .char_indices()
                .nth(c)
                .map_or(reason.len(), |(b, _)| b)
        };
        for r in &ranges {
            out.push(Line {
                text: reason[byte(r.start)..byte(r.end)].trim_end(),
                rgb: REASON_RGB,
                gap: 0.0,
            });
        }
    }
    out
}

pub fn draw(p: &mut Painter, state: &mut GuiState, ctx: &ScreenCtx) {
    draw_title(p, ctx, TITLE.get());

    let (_, list_y, content_w, list_h) = LAYOUT.content_rect(ctx.vw, ctx.vh);
    let bar = SCROLLBAR_GAP + SCROLLBAR_W;
    let row_w = (content_w - 2.0 * bar).min(MAX_W).floor();
    let list_x = ((ctx.vw - row_w) / 2.0).floor();

    let lines = lines(p, row_w);
    let content_h: f32 = lines.iter().map(|l| l.gap + LINE_HEIGHT).sum();

    let st = &mut state.networking;
    let max_scroll = (content_h - list_h).max(0.0);
    let keys = ctx.input.down_arrow as i32 - ctx.input.up_arrow as i32;
    let pages = ctx.input.page_down as i32 - ctx.input.page_up as i32;
    st.scroll =
        (st.scroll + keys as f32 * LINE_HEIGHT + pages as f32 * list_h).clamp(0.0, max_scroll);
    options::scroll_input(
        &mut st.scroll,
        &mut st.drag,
        ctx,
        list_x,
        row_w,
        list_y,
        list_h,
        content_h,
    );

    let clip = p.push_clip(list_x, list_y, row_w, list_h);
    let mut y = list_y - st.scroll;
    for line in &lines {
        y += line.gap;
        if y + LINE_HEIGHT >= list_y && y < list_y + list_h {
            p.text_plain(line.text, list_x, y.floor(), line.rgb, true);
        }
        y += LINE_HEIGHT;
    }
    p.pop_clip(clip);
    options::draw_scrollbar(p, st.scroll, list_x, row_w, list_y, list_h, content_h);

    if draw_done(p, ctx) {
        state.nav = Some(Screen::ManageStorage);
    }
}
