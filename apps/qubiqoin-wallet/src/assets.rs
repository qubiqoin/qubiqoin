// Derived from Genoryn Krypton (apps/krypton-wallet/src/assets.rs); see NOTICE.

//! Everything the window loads, embedded into the wallet binary: the shared
//! design assets (`design/assets`), the wallet's own page (`ui/`), and four
//! modules of the website, the very same files, read at build time and never
//! edited here: the mining calculator (`website/shared/calc.js`, so site and
//! wallet compute the same numbers), the stylised world of the DNA Map
//! (`worldmap.js`) and the 3D coin with its small WebGL layer (`coin3d.js`,
//! `gl.js`). The line icons in `ui/index.html` are the website's geometry too
//! (`website/icons.py`), vendored and checked by a test below.
//!
//! Nothing is loaded from the network and nothing is inline: the page works
//! under a Content-Security-Policy that allows this origin only.

macro_rules! design {
    ($p:literal) => {
        (
            concat!("assets/", $p),
            include_bytes!(concat!("../../../design/assets/", $p)).as_slice(),
        )
    };
}

macro_rules! ui {
    ($p:literal) => {
        (
            concat!("ui/", $p),
            include_bytes!(concat!("../ui/", $p)).as_slice(),
        )
    };
}

const FILES: &[(&str, &[u8])] = &[
    design!("tokens.css"),
    design!("fx.css"),
    design!("fx.js"),
    design!("theme-init.js"),
    design!("noise.png"),
    design!("loader/qbq-loader.css"),
    design!("loader/qbq-loader.js"),
    design!("brand/qubiqoin-mark.svg"),
    design!("brand/qubiqoin-mark-blue.svg"),
    design!("brand/qubiqoin-mark-on-dark.svg"),
    design!("brand/qubiqoin-mark-on-light.svg"),
    design!("brand/qubiqoin-tile-blue.svg"),
    design!("brand/qubiqoin-tile-dark.svg"),
    design!("brand/qubiqoin-lockup-horizontal-light.svg"),
    design!("brand/qubiqoin-lockup-horizontal-dark.svg"),
    design!("icons/favicon-32.png"),
    design!("fonts/inter-400.woff2"),
    design!("fonts/inter-600.woff2"),
    design!("fonts/inter-latin-ext.woff2"),
    design!("fonts/inter-cyrillic.woff2"),
    design!("fonts/space-grotesk-600.woff2"),
    design!("fonts/space-grotesk-700.woff2"),
    design!("fonts/space-grotesk-latin-ext.woff2"),
    design!("fonts/jetbrains-mono-400.woff2"),
    design!("fonts/jetbrains-mono-latin-ext.woff2"),
    design!("fonts/jetbrains-mono-cyrillic.woff2"),
    design!("fonts/Inter-OFL.txt"),
    design!("fonts/SpaceGrotesk-OFL.txt"),
    design!("fonts/JetBrainsMono-OFL.txt"),
    (
        "assets/calc.js",
        include_bytes!("../../../website/shared/calc.js").as_slice(),
    ),
    // The website's stylised world for the DNA Map, unchanged.
    (
        "assets/worldmap.js",
        include_bytes!("../../../website/shared/worldmap.js").as_slice(),
    ),
    // The website's 3D coin and the WebGL layer it stands on, unchanged
    // (source: website/shared/coin3d.js and website/shared/gl.js). The coin
    // imports "./gl.js", so both are served from the same directory.
    (
        "assets/coin3d.js",
        include_bytes!("../../../website/shared/coin3d.js").as_slice(),
    ),
    (
        "assets/gl.js",
        include_bytes!("../../../website/shared/gl.js").as_slice(),
    ),
    ui!("index.html"),
    ui!("app.css"),
    ui!("app.js"),
    ui!("views.js"),
    ui!("wallets.js"),
    ui!("wallets.css"),
    ui!("qr.js"),
    ui!("spend.js"),
    ui!("spend.css"),
    ui!("coin.js"),
    ui!("charts.js"),
    ui!("live.js"),
    ui!("netmap.js"),
    ui!("dash.js"),
    ui!("dash.css"),
    ui!("studio.css"),
    ui!("studio.js"),
    ui!("plans.js"),
    ui!("plans.css"),
    ui!("payments.js"),
    ui!("payments.css"),
    ui!("price.mjs"),
    ui!("bitcoin.mjs"),
    ui!("market.mjs"),
    ui!("funding.mjs"),
    ui!("market-math.mjs"),
    (
        "ui/exchange-terminal.css",
        include_bytes!("../../../website/shared/exchange-terminal.css").as_slice(),
    ),
    (
        "ui/exchange-terminal.js",
        include_bytes!("../../../website/shared/exchange-terminal.js").as_slice(),
    ),
    (
        "ui/quote-chart.css",
        include_bytes!("../../../website/shared/quote-chart.css").as_slice(),
    ),
    (
        "ui/quote-chart.js",
        include_bytes!("../../../website/shared/quote-chart.js").as_slice(),
    ),
    (
        "ui/quote-ticket.css",
        include_bytes!("../../../website/shared/quote-ticket.css").as_slice(),
    ),
    (
        "ui/quote-ticket.js",
        include_bytes!("../../../website/shared/quote-ticket.js").as_slice(),
    ),
    (
        "ui/order-tools.js",
        include_bytes!("../../../website/shared/order-tools.js").as_slice(),
    ),
    (
        "ui/exchange-chart.js",
        include_bytes!("../../../website/shared/exchange-chart.js").as_slice(),
    ),
    (
        "ui/market-model.mjs",
        include_bytes!("../../../integrations/chrome/market.mjs").as_slice(),
    ),
    ui!("echange.js"),
    ui!("audio.js"),
    (
        "assets/flags.woff2",
        include_bytes!("../../../website/shared/flags.woff2"),
    ),
    (
        "assets/flags-license.txt",
        include_bytes!("../../../website/shared/flags-license.txt"),
    ),
    (
        "assets/qid-card.js",
        include_bytes!("../../../website/shared/qid-card.js"),
    ),
];

/// Wallet icon id and the name of the same icon in `website/icons.py`. The
/// same list is in `tests/sync_icons.py`, which writes the vendored block.
pub const WEBSITE_ICONS: &[(&str, &str)] = &[
    ("overview", "layers"),
    ("history", "clock"),
    ("qid", "q"),
    ("mining", "chip"),
    ("dna", "nodes"),
    ("security", "shield"),
    ("about", "info"),
    ("info", "info"),
    ("lock", "lock"),
    ("search", "search"),
    ("theme", "theme"),
    ("copy", "copy"),
    ("check", "check"),
    ("alert", "warn"),
    ("external", "external"),
    ("wallet", "wallet"),
    ("key", "key"),
    ("chevron", "caret"),
    ("x", "close"),
    ("eye", "eye"),
    ("globe", "globe"),
    ("pick", "pickaxe"),
    ("box", "cube"),
    ("coins", "coins"),
    ("node", "node"),
    ("map", "map"),
    ("list", "list"),
    ("tag", "tag"),
    ("download", "download"),
    ("book", "book"),
];

/// The mining calculator exactly as the website ships it.
pub const CALC_JS: &[u8] = include_bytes!("../../../website/shared/calc.js");

pub fn content_type(path: &str) -> &'static str {
    match path.rsplit('.').next().unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "woff2" => "font/woff2",
        "txt" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

/// The embedded file at `path` (without a leading slash) and its type.
pub fn get(path: &str) -> Option<(&'static [u8], &'static str)> {
    let (name, bytes) = FILES.iter().find(|(p, _)| *p == path)?;
    Some((bytes, content_type(name)))
}

pub fn index() -> &'static [u8] {
    get("ui/index.html").map_or(b"", |(b, _)| b)
}

/// Every embedded path, for the tests.
pub fn paths() -> Vec<&'static str> {
    FILES.iter().map(|(p, _)| *p).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(path: &str) -> String {
        String::from_utf8(get(path).unwrap().0.to_vec()).unwrap()
    }

    #[test]
    fn the_page_and_its_parts_are_embedded() {
        for p in [
            "ui/index.html",
            "ui/app.css",
            "ui/app.js",
            "assets/tokens.css",
            "assets/fx.css",
            "assets/theme-init.js",
            "assets/loader/qbq-loader.js",
            "assets/fonts/inter-400.woff2",
            "assets/calc.js",
            "assets/coin3d.js",
            "assets/gl.js",
            "ui/coin.js",
            "ui/wallets.js",
            "ui/wallets.css",
            "ui/charts.js",
            "ui/live.js",
            "ui/netmap.js",
            "ui/dash.js",
            "ui/dash.css",
        ] {
            let (bytes, ct) = get(p).unwrap_or_else(|| panic!("{p} is missing"));
            assert!(!bytes.is_empty(), "{p}");
            assert_ne!(ct, "application/octet-stream", "{p}");
        }
        assert!(get("ui/../Cargo.toml").is_none());
        assert!(get("").is_none());
        assert_eq!(
            get("assets/calc.js").unwrap().1,
            "text/javascript; charset=utf-8"
        );
    }

    #[test]
    fn the_wallet_uses_the_same_calculator_file_as_the_website() {
        let on_disk = std::fs::read(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../website/shared/calc.js"),
        )
        .unwrap();
        assert_eq!(get("assets/calc.js").unwrap().0, on_disk.as_slice());
        assert_eq!(CALC_JS, on_disk.as_slice());
        assert!(text("ui/views.js").contains("/assets/calc.js"));
    }

    fn website(file: &str) -> String {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../website")
            .join(file);
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
    }

    #[test]
    fn the_coin_is_the_websites_coin_and_stays_off_when_effects_are_reduced() {
        assert_eq!(text("assets/coin3d.js"), website("shared/coin3d.js"));
        assert_eq!(text("assets/gl.js"), website("shared/gl.js"));
        // The module the page loads is the one embedded here, and it finds its
        // WebGL layer next to itself.
        let coin = text("ui/coin.js");
        assert!(coin.contains("import(\"/assets/coin3d.js\")"));
        assert!(text("assets/coin3d.js").contains("from \"./gl.js\""));
        // It is loaded only after the three conditions were checked: effects
        // not reduced in Settings, no reduced motion asked by the system, a
        // wide window.
        let load = coin.find("import(\"/assets/coin3d.js\")").unwrap();
        let before = &coin[..load];
        for needed in [
            "data-fx",
            "prefers-reduced-motion: reduce",
            "min-width: 760px",
            "if (quiet())",
        ] {
            assert!(before.contains(needed), "coin.js checks {needed} first");
        }
        // The website's layer refuses by itself as well.
        let gl = text("assets/gl.js");
        assert!(gl.contains("if (!fx.allowed()) return null;"));
        // Without a drawn frame the static coin stays: the style hides it only
        // under a slot the module marked.
        assert!(text("ui/app.css").contains(".emblem:has(.coin-live.is-3d) .coin-static"));
    }

    #[test]
    fn the_icons_are_the_websites_icons() {
        let source = website("icons.py");
        let html = text("ui/index.html");
        let begin = html.find("<!-- icons:website begin -->").unwrap();
        let end = html.find("<!-- icons:website end -->").unwrap();
        let block = &html[begin..end];
        assert_eq!(block.matches("<symbol ").count(), WEBSITE_ICONS.len());
        for (id, name) in WEBSITE_ICONS {
            // In icons.py:  "name": '<geometry>',
            let key = format!("    \"{name}\": '");
            let at = source
                .find(&key)
                .unwrap_or_else(|| panic!("website/icons.py has no icon {name}"));
            let geometry = source[at + key.len()..].split('\'').next().unwrap();
            let symbol = format!("<symbol id=\"i-{id}\" viewBox=\"0 0 24 24\">{geometry}</symbol>");
            assert!(
                block.contains(&symbol),
                "icon {id} differs from website/icons.py ({name}); run tests/sync_icons.py"
            );
        }
        // Every icon the page asks for exists in the sprite.
        for file in [
            "ui/index.html",
            "ui/app.js",
            "ui/views.js",
            "ui/wallets.js",
            "ui/dash.js",
            "ui/netmap.js",
        ] {
            let t = text(file);
            for part in t.split("icon(\"").skip(1) {
                let name = part.split('"').next().unwrap();
                assert!(
                    html.contains(&format!("<symbol id=\"i-{name}\"")),
                    "{file} uses the icon {name}, which is not in the sprite"
                );
            }
            for part in t.split("icon: \"").skip(1) {
                let name = part.split('"').next().unwrap();
                assert!(
                    html.contains(&format!("<symbol id=\"i-{name}\"")),
                    "{file} uses the icon {name}, which is not in the sprite"
                );
            }
            for part in t.split("href=\"#i-").skip(1) {
                let name = part.split('"').next().unwrap();
                assert!(
                    html.contains(&format!("<symbol id=\"i-{name}\"")),
                    "{file} uses the icon {name}, which is not in the sprite"
                );
            }
        }
    }

    #[test]
    fn nothing_inline_and_nothing_from_elsewhere() {
        let html = text("ui/index.html");
        let lower = html.to_lowercase();
        // No inline script, no inline style, no event handler attributes.
        assert!(!lower.contains("<style"), "no <style> element");
        assert!(!lower.contains(" style="), "no style attribute");
        for part in lower.split("<script").skip(1) {
            let tag = part.split('>').next().unwrap_or("");
            assert!(
                tag.contains("src="),
                "every script has a src: <script{tag}>"
            );
            let body = part.split_once('>').map_or("", |x| x.1);
            let inline = body.split("</script>").next().unwrap_or("");
            assert!(inline.trim().is_empty(), "no inline script body");
        }
        for attr in [
            " onclick=",
            " onload=",
            " onerror=",
            " oninput=",
            " onchange=",
            " onkeydown=",
            " onsubmit=",
        ] {
            assert!(!lower.contains(attr), "no {attr} attribute");
        }
        assert!(!lower.contains("javascript:"));
        // Nothing is loaded from another origin.
        for file in [
            "ui/studio.js",
            "ui/studio.css",
            "ui/plans.js",
            "ui/plans.css",
            "ui/payments.js",
            "ui/payments.css",
            "ui/audio.js",
            "ui/echange.js",
            "ui/exchange-terminal.js",
            "ui/quote-chart.js",
            "ui/quote-ticket.js",
            "ui/exchange-chart.js",
            "ui/bitcoin.mjs",
            "ui/market.mjs",
            "ui/funding.mjs",
            "ui/market-math.mjs",
            "ui/market-model.mjs",
            "ui/price.mjs",
            "assets/qid-card.js",
            "ui/index.html",
            "ui/app.css",
            "ui/app.js",
            "ui/views.js",
            "ui/wallets.js",
            "ui/wallets.css",
            "ui/qr.js",
            "ui/coin.js",
            "ui/charts.js",
            "ui/live.js",
            "ui/netmap.js",
            "ui/dash.js",
            "ui/dash.css",
            "assets/coin3d.js",
            "assets/gl.js",
            "assets/calc.js",
            "assets/worldmap.js",
        ] {
            let t = text(file);
            for (i, _) in t.match_indices("http") {
                let rest = &t[i..(i + 60).min(t.len())];
                if rest.starts_with("http://") || rest.starts_with("https://") {
                    // Allow the SVG namespace and the exact public link
                    // formatter. Both are strings, never remote resources.
                    let clipboard = file == "ui/market-model.mjs"
                        && t[..i].ends_with("export const link = id => \"")
                        && rest.starts_with("https://qubiqoin.com/exchange/#\" + id;");
                    assert!(
                        clipboard || rest.starts_with("http://www.w3.org/"),
                        "{file} mentions {rest:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn english_only_and_no_emojis() {
        for file in [
            "ui/index.html",
            "ui/app.js",
            "ui/views.js",
            "ui/app.css",
            "ui/wallets.js",
            "ui/wallets.css",
            "ui/charts.js",
            "ui/live.js",
            "ui/netmap.js",
            "ui/dash.js",
            "ui/dash.css",
        ] {
            let t = text(file);
            // Upstream's language machinery is gone.
            for word in ["GKI18N", "setLanguage", "i18n", "data-i18n", "locale"] {
                assert!(!t.contains(word), "{file} still has {word}");
            }
            for c in t.chars() {
                let u = c as u32;
                let emoji = (0x1F000..=0x1FAFF).contains(&u)
                    || (0x2600..=0x27BF).contains(&u)
                    || (0xFE00..=0xFE0F).contains(&u);
                assert!(!emoji, "{file} contains the emoji {c:?}");
            }
        }
    }

    #[test]
    fn market_modules_have_no_independent_network_access() {
        for file in [
            "ui/market.mjs",
            "ui/funding.mjs",
            "ui/market-math.mjs",
            "ui/market-model.mjs",
            "ui/exchange-terminal.js",
            "ui/quote-chart.js",
            "ui/quote-ticket.js",
            "ui/exchange-chart.js",
        ] {
            for forbidden in [
                "fetch(",
                "XMLHttpRequest",
                "WebSocket",
                "sendBeacon",
                "location.",
                ".href",
                "window.open",
                "import(",
            ] {
                assert!(
                    !text(file).contains(forbidden),
                    "{file} contains {forbidden}"
                );
            }
        }
    }

    #[test]
    fn the_page_never_writes_network_text_as_markup() {
        // The page has one way to put text into the document: text nodes.
        // `innerHTML`, `outerHTML`, `insertAdjacentHTML` and `document.write`
        // are not used anywhere.
        for file in [
            "ui/app.js",
            "ui/views.js",
            "ui/wallets.js",
            "ui/market.mjs",
            "ui/funding.mjs",
            "ui/exchange-terminal.js",
            "ui/quote-chart.js",
            "ui/quote-ticket.js",
            "ui/exchange-chart.js",
            "ui/market-math.mjs",
            "ui/market-model.mjs",
            "ui/qr.js",
            "ui/coin.js",
            "ui/charts.js",
            "ui/live.js",
            "ui/netmap.js",
            "ui/dash.js",
            "assets/coin3d.js",
            "assets/gl.js",
            "assets/calc.js",
            "assets/worldmap.js",
        ] {
            let t = text(file);
            for forbidden in [
                "innerHTML",
                "outerHTML",
                "insertAdjacentHTML",
                "document.write",
                "eval(",
                "new Function",
            ] {
                assert!(!t.contains(forbidden), "{file} uses {forbidden}");
            }
        }
    }

    #[test]
    fn the_lock_screen_is_still_without_motion_when_asked_and_helps_with_the_password() {
        let css = text("ui/wallets.css");
        let js = text("ui/wallets.js");
        assert!(text("ui/index.html").contains("href=\"/ui/wallets.css\""));
        assert!(text("ui/app.js").contains("from \"/ui/wallets.js\""));
        // Every animation of the screen stops with reduced motion, from the
        // system or from Settings.
        for (rules, label) in [
            (
                css.split("html[data-fx=\"low\"] .lk-card")
                    .nth(1)
                    .unwrap_or(""),
                "data-fx",
            ),
            (
                css.split("@media (prefers-reduced-motion: reduce)")
                    .nth(1)
                    .unwrap_or(""),
                "reduced motion",
            ),
        ] {
            for moving in [".lk-orbit", ".lk-sweep", ".lk-halo", ".lk-shake"] {
                assert!(rules.contains(moving), "{moving} keeps moving with {label}");
            }
        }
        // Show and hide, Caps Lock, an error that is announced, and the
        // wallet's name and network.
        for needed in [
            "getModifierState(\"CapsLock\")",
            "\"aria-pressed\"",
            "role: \"alert\"",
            "id: \"unlockPw\"",
            "id: \"unlockBtn\"",
            "netWords(S)",
            "active.name",
        ] {
            assert!(js.contains(needed), "the lock screen lacks {needed}");
        }
        // A locked wallet never shows an amount.
        assert!(js.contains("No amount while locked"));
    }

    #[test]
    fn preview_does_not_promote_unverified_quotes() {
        let html = text("ui/index.html").to_lowercase();
        let js = text("ui/views.js").to_lowercase() + &text("ui/app.js").to_lowercase();
        for phrase in ["coming soon", "data-tab=\"swap\"", "data-tab=\"market\""] {
            assert!(!html.contains(phrase) && !js.contains(phrase), "{phrase}");
        }
        // The preview does not present a synthetic fiat quote.
        for sign in ["usd", "eur", "$ "] {
            assert!(!js.contains(&format!("\"{sign}")), "{sign}");
        }
        // The initial label and Mainnet view show accounts, never a quote.
        // Only the private test book can calculate a reference price.
        let book = text("ui/echange.js");
        let archive = text("ui/market.mjs");
        assert!(js.contains("qbq and bitcoin accounts"));
        assert!(book.contains("QBQ and Bitcoin accounts"));
        assert!(book.contains("No verified price") && book.contains("referencePrice("));
        assert!(archive.contains("Cancellations only"));
        for unsupported in [
            "referencePrice(",
            "Quick Swap",
            "Publish request",
            "Buy QBQ",
        ] {
            assert!(!archive.contains(unsupported), "{unsupported}");
        }
    }

    #[test]
    fn the_dashboard_is_light_on_a_rig_and_still_when_asked() {
        let html = text("ui/index.html");
        assert!(html.contains("href=\"/ui/dash.css\"") && html.contains("id=\"dashBtn\""));
        let app = text("ui/app.js");
        assert!(app.contains("from \"/ui/dash.js\"") && app.contains("from \"/ui/live.js\""));
        // Charts draw on change only, through one scheduler that waits while
        // the window is hidden; the poller stops then too.
        let charts = text("ui/charts.js");
        assert!(
            charts.contains("requestAnimationFrame(flush)")
                && charts.contains("if (document.hidden) return;")
        );
        assert!(charts.contains("prefers-reduced-motion: reduce") && charts.contains("data-fx"));
        let live = text("ui/live.js");
        assert!(live.contains("document.hidden") && live.contains("want("));
        // Pulses only on real events, and none with less motion.
        let map = text("ui/netmap.js");
        assert!(map.contains("if (quiet())") && map.contains("document.hidden"));
        assert!(map.contains("peer_countries") && !map.contains("Math.random"));
        // Esc leaves; estimates say so; nothing comes from another origin.
        let dash = text("ui/dash.js");
        assert!(dash.contains("e.key === \"Escape\"") && dash.contains("\"Estimate\""));
        assert!(dash.contains("from \"/assets/calc.js\""));
        let css = text("ui/dash.css");
        assert!(
            css.contains("@media (prefers-reduced-motion: reduce)")
                && css.contains("html[data-fx=\"low\"]")
        );
    }
}
