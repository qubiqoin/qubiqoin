"""Small self-contained vector illustrations for the primary section headers."""
from icons import ICONS

GLYPHS = {
    "network": "nodes", "mining": "chip", "post-quantum": "key", "why": "scale",
    "q-id": "at", "news": "doc", "about": "landmark", "faq": "help",
    "brand": "image", "download": "download", "start": "wallet", "docs": "book",
    "community": "people", "developers": "terminal", "chrome": "globe",
    "security": "shield", "privacy": "lock",
}


def illustrate(content, key):
    """Header pictures are decorative. Keep them out of the search text."""
    if key not in GLYPHS:
        return content
    marker = '<header class="page-head">'
    if marker not in content:
        return content
    glyph = ICONS[GLYPHS[key]]
    halo = ''.join(f'<ellipse cx="180" cy="150" rx="{w}" ry="{w * .44}" opacity="{o}"/>'
                   for w, o in ((175, .17), (156, .48), (130, .35)))
    art = f"""<svg class="section-art" aria-hidden="true" viewBox="0 0 360 244" fill="none">
<defs>
  <linearGradient id="sa-frame" x1="0" y1="0" x2="1" y2=".6">
    <stop stop-color="#fb1437"/><stop offset=".32" stop-color="#ffb9b9"/>
    <stop offset=".56" stop-color="#e81231"/><stop offset="1" stop-color="#530313"/>
  </linearGradient>
  <linearGradient id="sa-red" x1=".2" y1=".1" x2=".8" y2=".9">
    <stop stop-color="#ff384e"/><stop offset=".55" stop-color="#de071f"/><stop offset="1" stop-color="#760014"/>
  </linearGradient>
  <linearGradient id="sa-glass" x1=".1" y1="0" x2=".76" y2="1">
    <stop stop-color="#5f192a"/><stop offset=".4" stop-color="#220812"/><stop offset=".8" stop-color="#110d16"/><stop offset="1" stop-color="#340211"/>
  </linearGradient>
  <radialGradient id="sa-halo"><stop stop-color="#ff0a32" stop-opacity=".42"/><stop offset="1" stop-color="#f50628" stop-opacity="0"/></radialGradient>
  <path id="sa-board" d="M165 20Q180 12 195 20L270 61Q287 70 270 80L195 122Q180 130 165 122L90 80Q73 70 90 61Z"/>
</defs>
<ellipse cx="180" cy="125" rx="180" ry="121" fill="url(#sa-halo)"/>
<g stroke="currentColor" stroke-width=".7">{halo}
  <path d="M15 79L314 224M345 80L50 221M26 194L333 42M35 43L334 198" stroke-dasharray="2 6" opacity=".42"/>
</g>
<g fill="currentColor"><circle cx="24" cy="150" r="3"/><circle cx="323" cy="123" r="3.5"/><circle cx="52" cy="175" r="2"/><circle cx="270" cy="207" r="2"/></g>
<g stroke="url(#sa-frame)" stroke-width="1.1">
  <use href="#sa-board" y="89" fill="#30010b" opacity=".35"/>
  <use href="#sa-board" y="75" fill="url(#sa-glass)"/>
  <use href="#sa-board" y="57" fill="url(#sa-red)"/>
  <use href="#sa-board" y="48" fill="url(#sa-glass)"/>
</g>
<path d="M82 119v-35m196 35V84m-98 95v-40" stroke="#ff203b" stroke-dasharray="2 4"/>
<use href="#sa-board" y="17" fill="url(#sa-red)" stroke="#ff5e73" stroke-width="2"/>
<use href="#sa-board" y="10" fill="url(#sa-glass)" stroke="url(#sa-frame)" stroke-width="1.8"/>
<g transform="translate(180 81) scale(4.15 3.25) rotate(-18) translate(-12 -12)" stroke-linecap="round" stroke-linejoin="round">
  <g transform="translate(0 1.4)" stroke="#ff1432" stroke-width="2.3">{glyph}</g>
  <g stroke="#fff" stroke-width="1.65">{glyph}</g>
</g>
<path d="M300 47v16m-8-8h16M45 105v10m-5-5h10" stroke="currentColor"/>
</svg>"""
    return content.replace(marker, '<header class="page-head illustrated">' + art, 1)
