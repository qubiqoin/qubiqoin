"""The QCoin landing illustration, rendered as inline vectors from the brand mark."""

import math
import random


def draw(paths):
    ring, tail = paths
    # Coordinates are in the plane of the face. Repeated ridges on the offset
    # cylinder give the coin an edge at every display scale.
    edge = []
    for i in range(99):
        a = math.pi * i / 98
        x, y = 172 * math.cos(a), 172 * math.sin(a)
        edge.append(f'M{x:.1f} {y:.1f}v21')
    rng = random.Random(217)
    dust = ''.join(f'<circle cx="{rng.randrange(-27,680)}" cy="{rng.randrange(6,474)}" '
                   f'r="{rng.uniform(.45,1.65):.1f}" opacity="{rng.uniform(.12,.68):.2f}"/>'
                   for _ in range(126))
    waves = ''.join(f'<path d="M-66 {367+i*3}C135 {400-i*6} 480 {163+i*14} 767 {50+i*3}"/>'
                    for i in range(21))
    return f"""<div class="qcoin-art">
<svg class="qc-scene" aria-hidden="true" viewBox="0 0 650 480" xmlns="http://www.w3.org/2000/svg">
  <defs>
    <radialGradient id="qc-aura">
      <stop stop-color="#ff0528" stop-opacity=".55"/>
      <stop offset=".59" stop-color="#f30930" stop-opacity=".16"/>
      <stop offset="1" stop-color="#fa0726" stop-opacity="0"/>
    </radialGradient>
    <linearGradient id="qc-rim" x2=".92" y2=".3">
      <stop stop-color="#771122"/><stop offset=".13" stop-color="#ff1e3b"/>
      <stop offset=".26" stop-color="#ffdad9"/><stop offset=".43" stop-color="#db0825"/>
      <stop offset=".68" stop-color="#560415"/><stop offset=".92" stop-color="#fe2742"/>
      <stop offset="1" stop-color="#ffbcbc"/>
    </linearGradient>
    <linearGradient id="qc-face" x2=".78" y2="1">
      <stop stop-color="#ff4560"/><stop offset=".07" stop-color="#630a19"/>
      <stop offset=".31" stop-color="#280e14"/><stop offset=".64" stop-color="#0a080c"/>
      <stop offset=".9" stop-color="#29060e"/><stop offset="1" stop-color="#ca0920"/>
    </linearGradient>
    <linearGradient id="qc-mark" x2=".55" y2="1">
      <stop stop-color="#ffc8c4"/><stop offset=".24" stop-color="#ff5b66"/>
      <stop offset=".68" stop-color="#ff0629"/><stop offset="1" stop-color="#bd001e"/>
    </linearGradient>
    <linearGradient id="qc-ripple" x1="0" x2="1" gradientUnits="objectBoundingBox">
      <stop stop-color="#ff2447" stop-opacity="0"/>
      <stop offset=".32" stop-color="#ff2447" stop-opacity=".84"/>
      <stop offset=".86" stop-color="#ff2447"/>
      <stop offset="1" stop-color="#ff2447" stop-opacity="0"/>
    </linearGradient>
    <linearGradient id="qc-light">
      <stop stop-color="#ff3555" stop-opacity="0"/><stop offset=".5" stop-color="#ffe3e0"/>
      <stop offset=".68" stop-color="#ff163b"/><stop offset="1" stop-color="#ff163b" stop-opacity="0"/>
    </linearGradient>
    <clipPath id="qc-disc"><circle r="165"/></clipPath>
    <linearGradient id="qc-polish" x2="1" y2="0">
      <stop stop-color="#fff" stop-opacity="0"/><stop offset=".42" stop-color="#fff" stop-opacity=".11"/>
      <stop offset=".5" stop-color="#fff" stop-opacity=".34"/><stop offset=".56" stop-color="#fff" stop-opacity=".075"/>
      <stop offset="1" stop-color="#fff" stop-opacity="0"/>
    </linearGradient>
    <radialGradient id="qc-flare"><stop stop-color="white"/><stop offset=".18" stop-color="#ff6d73"/>
      <stop offset="1" stop-color="#ff0c2b" stop-opacity="0"/></radialGradient>
    <path id="qc-ring" d="{ring}"/>
    <path id="qc-tail" d="{tail}"/>
  </defs>
  <ellipse cx="336" cy="244" rx="371" ry="289" fill="url(#qc-aura)"/>
  <g class="qc-stars" fill="#ff5a6b">{dust}</g>
  <g class="qc-filaments" stroke="url(#qc-ripple)" stroke-width=".75" fill="none" opacity=".14">{waves}</g>
  <g transform="translate(336 229) rotate(-26)">
    <g class="qc-plane" stroke="#ff364b" fill="none">
      <ellipse rx="326" ry="101" opacity=".74"/>
      <ellipse class="qc-ticks" rx="283" ry="234" opacity=".27" stroke-dasharray="1 6"/>
      <ellipse rx="296" ry="204" opacity=".24"/>
      <ellipse rx="345" ry="131" opacity=".32"/>
    </g>
    <defs>
      <radialGradient id="qc-depth" cx=".41" cy=".35" r=".67">
        <stop stop-color="#ff1642" stop-opacity=".01"/>
        <stop offset=".71" stop-color="#ff1233" stop-opacity=".09"/>
        <stop offset=".94" stop-color="#fd072d" stop-opacity=".27"/>
        <stop offset="1" stop-color="#fc6c78" stop-opacity=".54"/>
      </radialGradient>
    </defs>
    <g class="qc-shell">
      <circle r="210" fill="url(#qc-depth)" stroke="#ff4159" stroke-opacity=".58"/>
      <circle r="216" fill="none" stroke="#ff4159" stroke-opacity=".64" stroke-dasharray="1 8" stroke-width="3"/>
      <g class="qc-mesh" fill="none" stroke="#ff4056">
        <path stroke-opacity=".24" stroke-width=".67"/>
        <path stroke-opacity=".58" stroke-width=".85"/>
      </g>
      <g class="qc-pins" fill="url(#qc-flare)"></g>
    </g>
    <g class="qc-behind"></g>
    <g class="qc-body" transform="scale(.82)">
    <g class="qc-projection" transform="scale(1 .88)">
      <g class="qc-side">
      <circle cy="21" r="173" fill="url(#qc-rim)" stroke="#ed1533" stroke-width="2"/>
      <path d="{''.join(edge)}" stroke="#35010a" stroke-width="2.5" opacity=".77"/>
      </g>
      <circle r="173" fill="url(#qc-rim)" stroke="url(#qc-light)" stroke-width="1.8"/>
      <circle r="166" fill="url(#qc-face)" stroke="#720518" stroke-width="2"/>
      <circle r="159" fill="none" stroke="url(#qc-rim)" stroke-width="1.5"/>
      <circle class="qc-dial" r="151" fill="none" stroke="url(#qc-rim)" stroke-dasharray="1 5" stroke-width="6"/>
      <circle r="141" fill="none" stroke="#ff5066" opacity=".46"/>
      <g class="qc-symbol" transform="rotate(11) scale(3.3) translate(-32 -32)">
        <use href="#qc-ring" y="2" fill="#800219"/><use href="#qc-tail" y="2" fill="#8b6265"/>
        <use href="#qc-ring" fill="url(#qc-mark)" stroke="#ff9499" stroke-width=".35"/>
        <use href="#qc-tail" fill="white"/>
      </g>
      <g clip-path="url(#qc-disc)"><rect class="qc-glint" transform="rotate(18) translate(-320 0)" x="-85" y="-184" width="170" height="368" fill="url(#qc-polish)"/></g>
    </g>
    </g>
    <g class="qc-front">
      <path d="M-296 0A296 204 0 0 0 296 0" stroke="url(#qc-light)" stroke-width="1.1" fill="none"/>
      <path d="M-326 0A326 101 0 0 0 326 0" stroke="url(#qc-light)" stroke-width="1.65" fill="none"/>
      <path d="M-345 0A345 131 0 0 0 345 0" stroke="url(#qc-light)" opacity=".52" fill="none"/>
      <g fill="#fff"><circle cx="-231" cy="71" r="3.8"/><circle cx="283" cy="50" r="2.8"/></g>
    </g>
    <g class="qc-ahead"></g>
  </g>
</svg>
<button type="button" hidden class="qc-motion" aria-label="Pause coin animation" title="Pause coin animation">
  <svg aria-hidden="true" width="16" height="16" viewBox="0 0 16 16" fill="currentColor">
    <path class="qc-pause" d="M4 3h3v10H4zm5 0h3v10H9z"/>
    <path class="qc-play" d="M4 2l9 6-9 6z"/>
  </svg>
</button></div>"""
