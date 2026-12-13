"""Vector artwork around the landing pages' Bloch sphere.

Two projected orbital paths cross in front of and behind the existing sphere.
Everything here is decorative. The live observer map below uses separate data.
"""
import math
import random


def _orbital_path(radius, depth, angle, front):
    """Split one ellipse at its nodes to layer it around the sphere."""
    flip = -1 if front else 1
    path = f'M{radius} 0A{radius} {depth} 0 0 {int(front)} {-radius} 0'
    cls = "primary-orbit" if angle < 0 else "secondary-orbit"
    t = 0.26 if front else 0.78
    if angle > 0:
        t = 0.88 if front else 0.16
    x = radius * math.cos(t * math.pi)
    y = -flip * depth * math.sin(t * math.pi)
    dot = f'cx="{x:.1f}" cy="{y:.1f}"'
    return (f'<g class="{cls}" transform="rotate({angle})">'
            f'<path class="orbit-line" d="{path}" pathLength="1000"/>'
            f'<path class="orbit-trail" d="{path}" pathLength="1000"/>'
            f'<circle fill="url(#orb-halo)" opacity=".72" {dot} r="18"/><circle class="orbit-satellite" {dot} r="4.5"/>'
            f'<circle class="orbit-core" {dot} r="2"/></g>')


def illustration(front=False):
    layer = "front" if front else "back"
    pieces = [f'<svg class="orbit orbit-{layer}" viewBox="-300 -300 600 600" '
              'aria-hidden="true" focusable="false" fill="none">']
    if not front:
        # Reproducible positions keep both domains and static builds identical.
        rng = random.Random(110)
        pieces.append('<defs><radialGradient id="orb-halo"><stop class="orb-colour"/>'
                      '<stop offset="1" class="orb-colour" stop-opacity="0"/></radialGradient>'
                      '<linearGradient id="orb-waves"><stop class="orb-colour" stop-opacity="0"/>'
                      '<stop offset=".38" class="orb-colour"/><stop offset=".62" class="orb-blue"/>'
                      '<stop offset="1" class="orb-colour" stop-opacity="0"/></linearGradient></defs>')
        pieces.append('<g class="orbit-waves" stroke="url(#orb-waves)">')
        for i in range(24):
            # A pair of flowing contours, fanned out towards the edges.
            pieces.append(f'<path d="M-670 {140 + 5*i} C-385 {-92 + 13*i} -160 {247 - 9*i} '
                          f'60 {122 - 5*i} S370 {-210 + 16*i} 750 {-90 - 9*i}"/>')
        pieces.append('</g><g class="orbit-stars">')
        for _ in range(114):
            angle = rng.uniform(0, math.tau)
            r = rng.uniform(245, 473)
            x, y = r * math.cos(angle) * 1.24, r * math.sin(angle)
            if abs(y) > 302:
                continue
            pieces.append(f'<circle cx="{x:.1f}" cy="{y:.1f}" r="{rng.uniform(.45, 1.8):.1f}" '
                          f'opacity="{rng.uniform(.18, .8):.2f}"/>')
        pieces.append('</g><circle class="orbit-rim" r="229"/>'
                      '<circle class="orbit-ticks" r="247" stroke-dasharray="1 9"/>')
    pieces.extend((_orbital_path(370, 94, -22, front), _orbital_path(325, 136, 34, front), '</svg>'))
    return "".join(pieces)
