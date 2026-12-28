"""A freestanding QBQ mark on a machined graphite plinth.

Use the two public brand outlines for every cross-section of the extrusion.
The static projection is also the complete reduced-motion illustration.
"""
import math


def draw(paths):
    ring, tail = paths

    def wall(name, count):
        return ''.join(
            f'<use href="#qb-{name}" transform="translate({-i * .25:.2f} {i * .16:.2f})"'
            f' fill="url(#qb-{name}-edge)"/>'
            for i in range(count, 0, -1))

    # The instrument's index marks lie on the same ellipse as the light guide.
    ticks = []
    for i in range(108):
        a = i * math.tau / 108
        r = 191 if i % 9 else 184
        ticks.append(f'M{r*math.cos(a):.1f} {r*.239*math.sin(a):.1f} '
                     f'L{199*math.cos(a):.1f} {199*.239*math.sin(a):.1f}')
    return f"""<div class="qcoin-art">
<svg class="qc-scene" aria-hidden="true" viewBox="0 0 650 480" xmlns="http://www.w3.org/2000/svg">
 <defs>
  <path id="qb-ring" d="{ring}"/><path id="qb-stem" d="{tail}"/>
  <clipPath id="qb-mask"><use href="#qb-ring"/><use href="#qb-stem"/></clipPath>
  <linearGradient id="qb-ring-edge" x2=".36" y2="1">
    <stop stop-color="#580819"/><stop offset=".22" stop-color="#eb1837"/><stop offset=".35" stop-color="#6e0117"/>
    <stop offset=".55" stop-color="#bc0a22"/><stop offset=".72" stop-color="#500111"/><stop offset=".88" stop-color="#370615"/><stop offset="1" stop-color="#be001e"/>
  </linearGradient>
  <linearGradient id="qb-stem-edge" x2=".6" y2="1">
    <stop stop-color="#6e737f"/><stop offset=".26" stop-color="#353340"/><stop offset=".33" stop-color="#909098"/>
    <stop offset=".56" stop-color="#ebe5ed"/><stop offset=".9" stop-color="#716b79"/><stop offset="1" stop-color="#292631"/>
  </linearGradient>
  <linearGradient id="qb-red" x1=".25" x2=".66" y2="1">
    <stop stop-color="#ff9b9a"/><stop offset=".17" stop-color="#ff4956"/><stop offset=".48" stop-color="#f71437"/>
    <stop offset=".51" stop-color="#ff183d"/><stop offset=".86" stop-color="#cb001e"/><stop offset="1" stop-color="#ff3750"/>
  </linearGradient>
  <linearGradient id="qb-bevel" x2=".22" y2="1">
    <stop stop-color="#fff7ed"/><stop offset=".35" stop-color="#ff7e88"/><stop offset=".64" stop-color="#9d011e"/><stop offset=".92" stop-color="#ffa4a1"/><stop offset="1" stop-color="#ff4456"/>
  </linearGradient>
  <linearGradient id="qb-pearl" x1=".05" x2=".88" y2=".95">
    <stop stop-color="#ffffff"/><stop offset=".34" stop-color="#fffcfa"/><stop offset=".52" stop-color="#c9cbd4"/>
    <stop offset=".87" stop-color="#fefbff"/><stop offset="1" stop-color="#e0dde5"/>
  </linearGradient>
  <linearGradient id="qb-metal">
    <stop stop-color="#191921"/><stop offset=".065" stop-color="#64616c"/><stop offset=".14" stop-color="#28252d"/><stop offset=".23" stop-color="#100f15"/>
    <stop offset=".63" stop-color="#221e27"/><stop offset=".84" stop-color="#09080d"/><stop offset=".98" stop-color="#403b43"/><stop offset="1" stop-color="#0e0d13"/>
  </linearGradient>
  <linearGradient id="qb-polish" x1=".04" y1=".1" x2=".86" y2=".7">
    <stop stop-color="#55515d"/><stop offset=".22" stop-color="#29262f"/><stop offset=".48" stop-color="#111119"/><stop offset=".8" stop-color="#231c26"/><stop offset="1" stop-color="#111116"/>
  </linearGradient>
  <linearGradient id="qb-rim">
    <stop stop-color="#33323e"/><stop offset=".1" stop-color="#f9e5e7"/><stop offset=".35" stop-color="#585965"/>
    <stop offset=".68" stop-color="#221d28"/><stop offset=".87" stop-color="#cdafb6"/><stop offset="1" stop-color="#515057"/>
  </linearGradient>
  <linearGradient id="qb-shine">
    <stop stop-color="white" stop-opacity="0"/><stop offset=".44" stop-color="#fff" stop-opacity=".17"/>
    <stop offset=".5" stop-color="#fff" stop-opacity=".52"/><stop offset="1" stop-color="#fff" stop-opacity="0"/>
  </linearGradient>
  <radialGradient id="qb-light">
    <stop stop-color="#ff3752"/><stop offset=".47" stop-color="#f70c35" stop-opacity=".38"/>
    <stop offset="1" stop-color="#ed0025" stop-opacity="0"/>
  </radialGradient>
  <radialGradient id="qb-shadow">
    <stop stop-color="#030207"/><stop offset=".63" stop-color="#070409" stop-opacity=".72"/>
    <stop offset="1" stop-color="#10000b" stop-opacity="0"/>
  </radialGradient>
 </defs>
 <ellipse cx="326" cy="235" rx="296" ry="232" fill="url(#qb-light)" opacity=".21"/>
 <g transform="translate(325 366)">
  <ellipse cy="38" rx="289" ry="69" fill="url(#qb-shadow)" opacity=".75"/>
  <ellipse cy="31" rx="253" ry="56" fill="url(#qb-light)" opacity=".5"/>
  <path fill="url(#qb-metal)" stroke="#211923" d="M-208 10v18a208 49 0 0 0 416 0V10Z"/>
  <ellipse cy="16" rx="207" ry="49" fill="#180e19" stroke="#f70a31" stroke-width="2.5"/>
  <path d="M-206 16a206 49 0 0 0 412 0" fill="none" stroke="#ff8d99" stroke-width="1.1"/>
  <path fill="url(#qb-metal)" d="M-213 -1v11a213 51 0 0 0 426 0V-1Z"/>
  <ellipse cy="-1" rx="213" ry="51" stroke="url(#qb-rim)" stroke-width="1.5" fill="url(#qb-polish)"/>
  <path d="{' '.join(ticks)}" stroke="#faf1f2" opacity=".4" stroke-width=".92" />
  <ellipse rx="171" ry="40.9" stroke="#9d888b" stroke-width=".65" fill="#0f0d14"/>
  <ellipse rx="165" ry="39.4" fill="none" stroke="#b81130" stroke-width="1.25"/>
  <ellipse class="qb-trace" rx="165" ry="39.4" pathLength="600" stroke-dasharray="84 216" stroke="#ff8e99" stroke-width="2" fill="none"/>
  <ellipse class="qb-bloom" rx="160" ry="40" fill="url(#qb-light)" opacity=".56"/>
  <ellipse class="qb-foot" cx="-8" cy="2" rx="128" ry="28" fill="url(#qb-shadow)"/>
 </g>
 <g class="qb-mark" transform="matrix(4.48 .52 0 4.6 201 25)">
  <use href="#qb-ring" transform="translate(-6 3.84)" stroke="#ff2543" stroke-width=".65" fill="#790720"/>
  {wall('ring',24)}
  <use href="#qb-ring" fill="url(#qb-red)" stroke="url(#qb-bevel)" stroke-width=".74" stroke-linejoin="round"/>
  <use href="#qb-stem" transform="translate(-6 3.84)" stroke="#d4a7ad" stroke-width=".34" fill="#53515f"/>
  {wall('stem',24)}
  <use href="#qb-stem" fill="url(#qb-pearl)" stroke="#fff" stroke-width=".42" stroke-linejoin="round"/>
  <g clip-path="url(#qb-mask)">
    <path fill="#fff" opacity=".08" d="M-2 42Q15 12 67 18V-5H-2Z"/>
    <rect x="-15" y="-60" width="30" height="160" class="qb-glint" transform="translate(-60 0) skewX(-23)" fill="url(#qb-shine)"/>
  </g>
 </g>
</svg>
<button type="button" hidden class="qc-motion" aria-label="Pause logo animation" title="Pause logo animation">
 <svg aria-hidden="true" width="16" height="16" viewBox="0 0 16 16" fill="currentColor">
  <path class="qc-pause" d="M4 3h3v10H4zm5 0h3v10H9z"/>
  <path class="qc-play" d="M4 2l9 6-9 6z"/>
 </svg>
</button></div>"""
