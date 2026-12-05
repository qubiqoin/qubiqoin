"""The icon set of both sites: original line icons on a 24 x 24 grid, drawn with the text
colour (class .ic of the design system: no fill, stroke currentColor, round caps and joins).

build.py writes them once into /s/icons.svg, a sprite of <symbol> elements, and every page
references an icon with <use href="/s/icons.svg#i-name">. No icon font, no inline sprite.
"""

ICONS = {
    # navigation and sections
    "wallet": '<path d="M3.5 8.5A2.5 2.5 0 0 1 6 6h10.5a1.5 1.5 0 0 1 1.5 1.5V9"/><path d="M3.5 8.5v8A2.5 2.5 0 0 0 6 19h12.5a1.5 1.5 0 0 0 1.5-1.5v-7A1.5 1.5 0 0 0 18.5 9H6a2.5 2.5 0 0 1-2.5-2.5"/><path d="M16 14h.01"/>',
    "download": '<path d="M12 4v10.5M7.5 10.5 12 15l4.5-4.5"/><path d="M5 19.5h14"/>',
    "flag": '<path d="M6 21V4"/><path d="M6 4.5h11l-2.2 3.75L17 12H6"/>',
    "nodes": '<circle cx="12" cy="5.5" r="2.25"/><circle cx="5.5" cy="17.5" r="2.25"/><circle cx="18.5" cy="17.5" r="2.25"/><path d="M10.9 7.5 6.6 15.5M13.1 7.5l4.3 8M7.75 17.5h8.5"/>',
    "blocks": '<rect x="3.5" y="3.5" width="7" height="7" rx="1.5"/><rect x="13.5" y="3.5" width="7" height="7" rx="1.5"/><rect x="3.5" y="13.5" width="7" height="7" rx="1.5"/><rect x="13.5" y="13.5" width="7" height="7" rx="1.5"/>',
    "chip": '<rect x="6.5" y="6.5" width="11" height="11" rx="2"/><rect x="10" y="10" width="4" height="4" rx=".75"/><path d="M9.5 3.5v3M14.5 3.5v3M9.5 17.5v3M14.5 17.5v3M3.5 9.5h3M3.5 14.5h3M17.5 9.5h3M17.5 14.5h3"/>',
    "pickaxe": '<path d="M4 9.5C8 5 15 4 20 6.5 15.5 6.6 11.5 8.3 8.5 11.5"/><path d="m11 9 9 9.5-1.5 1.5L9.2 10.8"/>',
    # The mark of QUBIQOIN as a line drawing. An ornament (the divider of the landing pages), never a menu icon:
    # at 20 px it reads as a magnifying glass, which is why "Project" and "Q-ID" have icons of their own below.
    "q": '<rect x="4" y="4" width="13" height="13" rx="4.5"/><path d="m13.5 13.5 6 6"/>',
    # Q-ID, a readable name that stands for an address: the at sign of a handle.
    "at": '<circle cx="12" cy="12" r="3.4"/><path d="M15.4 8.6v4.6a2.3 2.3 0 0 0 4.6 0V12a8 8 0 1 0-3.3 6.5"/>',
    # Project (who started it, brand, community, how it is reviewed): a house with a pediment and columns.
    "landmark": '<path d="M12 4 4 9h16Z"/><path d="M6.75 9v7.5M12 9v7.5M17.25 9v7.5M5 16.5h14M3.75 19.75h16.5"/>',
    "chart": '<path d="M4 4.5v15h16"/><path d="m7.5 14.5 3.5-4 3 2.5 4.5-5.5"/>',
    "book": '<path d="M5 5.5A1.5 1.5 0 0 1 6.5 4H19v13H6.5A1.5 1.5 0 0 0 5 18.5Z"/><path d="M5 18.5A1.5 1.5 0 0 0 6.5 20H19"/><path d="M9 8.5h6"/>',
    "shield": '<path d="M12 3.5 5 6.25v5.25c0 4.3 2.9 7.7 7 9 4.1-1.3 7-4.7 7-9V6.25Z"/><path d="m9 12 2.1 2.1L15 10.2"/>',
    "lock": '<rect x="5.5" y="10.5" width="13" height="9.5" rx="2"/><path d="M8.5 10.5V8a3.5 3.5 0 0 1 7 0v2.5M12 14.5v2"/>',
    "scale": '<path d="M12 4v16M6 7.5h12M8.5 20h7"/><path d="m6 7.5-2.75 6a2.9 2.9 0 0 0 5.5 0ZM18 7.5l-2.75 6a2.9 2.9 0 0 0 5.5 0Z"/>',
    "help": '<circle cx="12" cy="12" r="8.5"/><path d="M9.7 9.5a2.4 2.4 0 1 1 3.5 2.2c-.8.45-1.2 1-1.2 1.8M12 16.75h.01"/>',
    "info": '<circle cx="12" cy="12" r="8.5"/><path d="M12 11v5.5M12 7.75h.01"/>',
    "image": '<rect x="3.5" y="4.5" width="17" height="15" rx="2.5"/><path d="m3.5 16 4.75-4.75 3.75 3.75 3-3 5.5 5.5"/><circle cx="15.25" cy="9" r="1.35"/>',
    "people": '<circle cx="9.5" cy="8" r="3.25"/><path d="M3.5 19.5v-1A4.5 4.5 0 0 1 8 14h3a4.5 4.5 0 0 1 4.5 4.5v1"/><path d="M15.5 5a3.25 3.25 0 0 1 0 6M17.5 14.2a4.5 4.5 0 0 1 3 4.3v1"/>',
    "layers": '<path d="m12 3.5 8.5 4.5-8.5 4.5L3.5 8Z"/><path d="m3.5 12 8.5 4.5 8.5-4.5M3.5 16l8.5 4.5 8.5-4.5"/>',
    "tag": '<path d="M3.5 12.2V4.5h7.7l9.3 9.3-7.7 7.7Z"/><circle cx="7.75" cy="8.75" r="1.25"/>',
    "coins": '<ellipse cx="9" cy="7" rx="5.5" ry="2.75"/><path d="M3.5 7v4.5c0 1.5 2.5 2.75 5.5 2.75M3.5 11.5V16c0 1.5 2.5 2.75 5.5 2.75"/><ellipse cx="15.5" cy="14" rx="5" ry="2.5"/><path d="M10.5 14v3.5c0 1.4 2.25 2.5 5 2.5s5-1.1 5-2.5V14"/>',
    "feather": '<path d="M19.5 4.5c-6-1-11.5 2.5-12.5 9L5.5 19"/><path d="M19.5 4.5c1 6-2.5 11.5-9 12.5H7M9 14.5l5.5-5.5"/>',
    "code": '<path d="m8.5 7.5-5 4.5 5 4.5M15.5 7.5l5 4.5-5 4.5M13.5 5l-3 14"/>',
    "terminal": '<rect x="3.5" y="4.5" width="17" height="15" rx="2.5"/><path d="m7.5 9.5 3 2.5-3 2.5M13 14.5h3.5"/>',
    "eye": '<path d="M2.75 12c1.2-2.3 4.4-6 9.25-6s8.05 3.7 9.25 6c-1.2 2.3-4.4 6-9.25 6s-8.05-3.7-9.25-6Z"/><circle cx="12" cy="12" r="2.75"/>',
    "globe": '<circle cx="12" cy="12" r="8.5"/><path d="M3.5 12h17M12 3.5c2.4 2.5 3.6 5.3 3.6 8.5s-1.2 6-3.6 8.5c-2.4-2.5-3.6-5.3-3.6-8.5s1.2-6 3.6-8.5Z"/>',
    "swap": '<path d="M4.5 8.5h13.5l-3-3M19.5 15.5H6l3 3"/>',
    "clock": '<circle cx="12" cy="12" r="8.5"/><path d="M12 7.25V12l3 1.9"/>',
    "key": '<circle cx="8" cy="15.5" r="3.75"/><path d="m10.75 12.75 9-9M16.5 7l2.75 2.75M13.75 9.75l2 2"/>',
    "node": '<rect x="3.5" y="4.5" width="17" height="6.5" rx="2"/><rect x="3.5" y="13" width="17" height="6.5" rx="2"/><path d="M7.25 7.75h.01M7.25 16.25h.01M11 7.75h5.5M11 16.25h5.5"/>',
    "cube": '<path d="m12 3.25 7.75 4.4v8.7L12 20.75l-7.75-4.4v-8.7Z"/><path d="m4.25 7.65 7.75 4.4 7.75-4.4M12 12.05v8.7"/>',
    "doc": '<path d="M6.5 3.5h7.75L18.5 7.75V19A1.5 1.5 0 0 1 17 20.5H6.5A1.5 1.5 0 0 1 5 19V5A1.5 1.5 0 0 1 6.5 3.5Z"/><path d="M14 3.5V8h4.5M8.5 12.5h7M8.5 16h7"/>',
    "bug": '<rect x="8" y="8.5" width="8" height="11" rx="4"/><path d="M9.6 8.4a2.4 2.4 0 0 1 4.8 0M4 13.5h4M16 13.5h4M5 8l3.2 2.4M19 8l-3.2 2.4M5 19.5 8.2 17M19 19.5 15.8 17M12 12.5v7"/>',
    "ban": '<circle cx="12" cy="12" r="8.5"/><path d="m6 6 12 12"/>',
    # controls
    "arrow": '<path d="M5 12h14M13 6.25 18.75 12 13 17.75"/>',
    "arrow-left": '<path d="M19 12H5M11 6.25 5.25 12 11 17.75"/>',
    "caret": '<path d="m7.5 10 4.5 4.5 4.5-4.5"/>',
    "menu": '<path d="M4 7.5h16M4 12h16M4 16.5h16"/>',
    "close": '<path d="m6.25 6.25 11.5 11.5M17.75 6.25l-11.5 11.5"/>',
    "theme": '<circle cx="12" cy="12" r="8.5"/><path d="M12 3.5a8.5 8.5 0 0 1 0 17Z" fill="currentColor" stroke="none"/>',
    "search": '<circle cx="11" cy="11" r="6.5"/><path d="m16 16 4.25 4.25"/>',
    "check": '<path d="m5 12.5 4.75 4.5L19 7.25"/>',
    "warn": '<path d="M12 4.25 2.9 19.5h18.2Z"/><path d="M12 10v4.5M12 17h.01"/>',
    "copy": '<rect x="8.5" y="8.5" width="11.5" height="11.5" rx="2"/><path d="M15.5 8.5V6A2 2 0 0 0 13.5 4H6a2 2 0 0 0-2 2v7.5a2 2 0 0 0 2 2h2.5"/>',
    "edit": '<path d="M4.5 19.5h4L19 9l-4-4L4.5 15.5Z"/><path d="m13 7 4 4"/>',
    "external": '<path d="M13.5 4.5h6v6M19.5 4.5 11 13"/><path d="M17.5 14v4a1.5 1.5 0 0 1-1.5 1.5H6A1.5 1.5 0 0 1 4.5 18V8A1.5 1.5 0 0 1 6 6.5h4"/>',
    "list": '<path d="M9 6.5h11M9 12h11M9 17.5h11M4.5 6.5h.01M4.5 12h.01M4.5 17.5h.01"/>',
    "hash": '<path d="M9.5 4 8 20M16 4l-1.5 16M4.5 9h15.5M4 15h15.5"/>',
    "table": '<rect x="3.5" y="4.5" width="17" height="15" rx="2"/><path d="M3.5 9.5h17M3.5 14.5h17M9.5 9.5v10"/>',
    "map": '<path d="m3.5 6.5 5.5-2 6 2 5.5-2v13l-5.5 2-6-2-5.5 2Z"/><path d="M9 4.5v13M15 6.5v13"/>',
}

SPRITE_PATH = "/s/icons.svg"

# The platforms of a release, as simple filled glyphs that are recognisable at 20 to 32 px:
# the four panes of Windows, a penguin for Linux, a honeycomb for Hive OS. They are written
# inline into the page (filled with currentColor, so they follow the theme), not into the
# sprite: the sprite holds line icons only.
OS_LOGOS = {
    "windows": '<path d="M3 3h8.4v8.4H3zM12.6 3H21v8.4h-8.4zM3 12.6h8.4V21H3zM12.6 12.6H21V21h-8.4z"/>',
    "linux": ('<path fill-rule="evenodd" d="M12 2.2c-2.4 0-3.9 1.9-3.9 4.4 0 1.3.3 2.2-.4 3.4-.9 1.5-2.6 3.4-2.6 6.2 0 1.1.3 2 .8 2.7.9 1.2 '
              '2.9 1.9 6.1 1.9s5.2-.7 6.1-1.9c.5-.7.8-1.6.8-2.7 0-2.8-1.7-4.7-2.6-6.2-.7-1.2-.4-2.1-.4-3.4 0-2.5-1.5-4.4-3.9-4.4Zm-1.4 3.3a.9.9 0 1 0 '
              '0 1.8.9.9 0 0 0 0-1.8Zm2.8 0a.9.9 0 1 0 0 1.8.9.9 0 0 0 0-1.8Zm-2.5 2.7h2.2L12 9.5ZM12 10.4c-1.9 0-3.3 2.2-3.3 5 0 2.4 1.3 3.9 3.3 3.9s3.3-1.5 '
              '3.3-3.9c0-2.8-1.4-5-3.3-5Z"/>'
              '<path d="M4.9 19.8c.3-1 1.6-1.5 2.9-1.1 1.2.4 2 1.4 1.7 2.3-.3.9-1.6 1.3-2.9.9-1.2-.4-2-1.3-1.7-2.1ZM19.1 19.8c-.3-1-1.6-1.5-2.9-1.1-1.2.4-2 '
              '1.4-1.7 2.3.3.9 1.6 1.3 2.9.9 1.2-.4 2-1.3 1.7-2.1Z"/>'),
    "hiveos": ('<path d="M8.06 4.59 11.52 6.59v4L8.06 12.59 4.6 10.59v-4ZM15.94 4.59l3.46 2v4l-3.46 2-3.46-2v-4ZM12 11.41l3.46 2v4L12 19.41l-3.46-2v-4Z"/>'),
}


def os_logo(name, cls="os-logo"):
    """The logo of a platform as an inline SVG. Decorative: the platform's name is always
    written next to it."""
    if name not in OS_LOGOS:
        raise KeyError(f"unknown platform logo: {name}")
    return f'<svg class="{cls}" viewBox="0 0 24 24" aria-hidden="true" focusable="false">{OS_LOGOS[name]}</svg>'


def ic(name, cls="ic"):
    if name not in ICONS:
        raise KeyError(f"unknown icon: {name}")
    return f'<svg class="{cls}" aria-hidden="true" focusable="false"><use href="{SPRITE_PATH}#i-{name}"/></svg>'


def sprite():
    """The content of /s/icons.svg."""
    syms = "\n".join(f'<symbol id="i-{k}" viewBox="0 0 24 24">{v}</symbol>' for k, v in ICONS.items())
    return ('<?xml version="1.0" encoding="UTF-8"?>\n'
            '<!-- QUBIQOIN line icons, 24 x 24 grid. Original artwork; MIT OR Apache-2.0. Generated by website/icons.py. -->\n'
            f'<svg xmlns="http://www.w3.org/2000/svg">\n{syms}\n</svg>\n')
