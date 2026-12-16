"""Writes the logo, icon, picture and pattern files here: python3 brand/build.py
Then brand-export (see HANDOFF.md) makes the PNGs and tokens.css, and python3 packaging/icon.py the app's icon files."""
import re
from pathlib import Path

import raccoon as r

here = Path(__file__).parent
INK, WALL, BLUE, SUN, WHITE = "#18222E", "#EDF0F3", "#2B55A0", "#FFC94D", "#FFFFFF"
# "RenderCraft" in Hanken Grotesk Bold, tracked -50, as shapes: (x, outline), 1000 units to the em
WORD = [
    (0, "M67 0V697H297Q382 697 434 672Q486 648 510 602Q535 557 535 495Q535 399 480 346Q426 294 325 288Q302 287 278 287Q254 287 237 287H196V0ZM446 0 271 302 403 318 595 0ZM196 403H284Q317 403 344 410Q372 418 389 438Q406 457 406 493Q406 530 389 549Q372 568 344 574Q317 581 284 581H196Z"),
    (562, "M281 -10Q217 -10 171 11Q125 32 96 68Q66 103 52 148Q38 194 38 244Q38 292 52 338Q66 384 94 421Q122 458 166 480Q211 503 273 503Q331 503 374 484Q417 464 445 430Q473 395 488 349Q502 303 502 251Q502 244 502 232Q501 219 499 205H162Q167 152 202 125Q236 98 288 98Q326 98 362 112Q398 125 426 150L488 66Q453 39 422 22Q391 5 358 -2Q324 -10 281 -10ZM379 267Q381 275 382 283Q384 291 384 298Q384 319 376 338Q368 356 354 370Q340 384 320 392Q301 399 276 399Q239 399 214 384Q189 369 176 346Q164 322 161 297H421Z"),
    (1053, "M61 0V493H186V381L166 379Q179 424 204 451Q229 478 262 490Q295 503 330 503Q414 503 462 456Q509 408 509 322V0H384V276Q384 338 362 366Q340 395 293 395Q257 395 234 378Q210 362 198 327Q186 292 186 236V0Z"),
    (1567, "M248 -10Q183 -10 136 24Q89 57 64 116Q38 174 38 247Q38 328 66 385Q95 442 143 472Q191 503 248 503Q288 503 322 486Q357 470 382 437Q407 404 415 353L390 360V697H513V0H390V132L419 146Q407 88 380 54Q354 19 320 4Q285 -10 248 -10ZM282 104Q319 104 346 122Q372 140 386 172Q401 204 401 247Q401 290 386 322Q372 354 346 372Q319 389 282 389Q246 389 219 372Q192 354 178 322Q163 291 163 247Q163 203 178 171Q192 139 219 122Q246 104 282 104Z"),
    (2091, "M281 -10Q217 -10 171 11Q125 32 96 68Q66 103 52 148Q38 194 38 244Q38 292 52 338Q66 384 94 421Q122 458 166 480Q211 503 273 503Q331 503 374 484Q417 464 445 430Q473 395 488 349Q502 303 502 251Q502 244 502 232Q501 219 499 205H162Q167 152 202 125Q236 98 288 98Q326 98 362 112Q398 125 426 150L488 66Q453 39 422 22Q391 5 358 -2Q324 -10 281 -10ZM379 267Q381 275 382 283Q384 291 384 298Q384 319 376 338Q368 356 354 370Q340 384 320 392Q301 399 276 399Q239 399 214 384Q189 369 176 346Q164 322 161 297H421Z"),
    (2582, "M61 0V493H186V359L167 357Q170 400 193 433Q216 466 250 484Q283 503 318 503Q343 503 366 496Q388 490 412 475L352 363Q341 369 324 374Q307 379 290 379Q270 379 252 372Q233 365 218 350Q204 335 195 310Q191 296 188 274Q186 253 186 212V0Z"),
    (2958, "M373 -16Q274 -16 198 30Q123 76 81 158Q39 240 39 349Q39 458 81 540Q123 621 198 667Q274 713 373 713Q484 713 564 658Q645 602 680 505L558 460Q536 521 488 555Q441 589 373 589Q311 589 264 560Q218 531 194 478Q169 424 169 349Q169 274 194 220Q218 166 264 137Q311 108 373 108Q441 108 488 142Q536 176 558 237L680 193Q645 96 564 40Q484 -16 373 -16Z"),
    (3617, "M61 0V493H186V359L167 357Q170 400 193 433Q216 466 250 484Q283 503 318 503Q343 503 366 496Q388 490 412 475L352 363Q341 369 324 374Q307 379 290 379Q270 379 252 372Q233 365 218 350Q204 335 195 310Q191 296 188 274Q186 253 186 212V0Z"),
    (3993, "M377 0 367 74V311Q367 355 340 376Q312 398 265 398Q226 398 186 382Q145 367 114 339L51 424Q103 466 158 484Q212 503 275 503Q377 503 434 452Q491 401 491 311V0ZM228 -10Q174 -10 132 10Q89 30 64 67Q40 104 40 152Q40 195 58 226Q75 256 104 272Q129 287 160 293Q190 299 225 299H378V207H243Q227 207 212 204Q196 202 185 193Q175 186 170 176Q165 165 165 152Q165 124 187 107Q209 90 246 90Q279 90 306 104Q334 119 350 144Q367 170 367 203L400 137Q387 85 360 52Q334 20 300 5Q266 -10 228 -10Z"),
    (4489, "M99 0V396H10V493H100V545Q100 609 121 644Q142 679 178 693Q213 707 254 707Q285 707 308 702Q330 696 351 686L311 591Q301 596 290 600Q279 603 268 603Q244 603 234 587Q224 571 224 544V493H329V396H224V0Z"),
    (4787, "M249 -10Q209 -10 175 5Q141 20 120 54Q100 88 100 145V608L226 675V179Q226 136 238 114Q249 92 283 92Q293 92 306 94Q318 96 333 100V5Q312 -3 291 -6Q270 -10 249 -10ZM10 396V493H333V396Z"),
]


def word(x, y, size, color):
    k = size / 1000
    return f'<g fill="{color}" transform="translate({x} {y}) scale({k:g} {-k:g})">' + "".join(f'<path transform="translate({dx})" d="{d}"/>' for dx, d in WORD) + "</g>"


def svg(w, h, body, box=None):
    return f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="{box or f"0 0 {w} {h}"}" width="{w}" height="{h}">{body}</svg>\n'


def out(path, text):
    (here / path).write_text(text)


BEAM = '<path d="M-260-20H180L1220 1020H780z" fill="#fff" opacity=".13"/>'
SMALL_BEAM = '<path d="M-8 0H6L38 32H24z" fill="#fff" opacity=".13"/>'
engraved, small = r.raccoon(), r.small()
TILE = (f'<clipPath id="t"><rect width="1000" height="1000" rx="200"/></clipPath><g clip-path="url(#t)">'
        f'<rect width="1000" height="1000" fill="{BLUE}"/>{BEAM}{engraved}</g>')
# in one colour: the small cut, with the tile for ink and everything light left open
MONO = re.sub(r'(fill|stroke)="(#[0-9A-Fa-f]{3,6})"', lambda m: f'{m[1]}="{INK if m[2] == r.INK else WHITE}"', small)
MONO = f'<clipPath id="t"><rect width="32" height="32" rx="6.4"/></clipPath><g clip-path="url(#t)"><rect width="32" height="32" fill="#7B8998"/>{MONO}</g>'


def lockup(color, tile=TILE, units=1000):
    """The raccoon's tile and the name, spaced as SketchCraft's are."""
    return svg(300, 64, f'<g transform="scale({64 / units:g})">{tile}</g>' + word(80, 46.5, 41, color))



out("logo/logo.svg", lockup(INK))
out("logo/logo-reversed.svg", lockup(WHITE))
out("logo/logo-mono.svg", lockup(INK, MONO, 32))
out("logo/logo-stacked.svg", svg(240, 160, f'<g transform="translate(70 4) scale(.1)">{TILE}</g>' + word(13, 146, 42, INK)))
out("logo/mark.svg", svg(1000, 1000, TILE))
out("logo/favicon.svg", svg(32, 32, f'<clipPath id="t"><rect width="32" height="32" rx="7"/></clipPath><g clip-path="url(#t)"><rect width="32" height="32" fill="{BLUE}"/>{SMALL_BEAM}{small}</g>'))
out("logo/app-icon.svg", svg(1000, 1000, f'<rect width="1000" height="1000" fill="{BLUE}"/>{BEAM}{engraved}'))
out("logo/app-icon-small.svg", svg(32, 32, f'<rect width="32" height="32" fill="{BLUE}"/>{SMALL_BEAM}{small}'))
out("imagery/raccoon.svg", svg(1000, 1000, engraved))
out("imagery/raccoon-small.svg", svg(32, 32, small))
# a window and its light on the floor, for empty screens
out("imagery/window-light.svg", svg(800, 500, f'<rect width="800" height="500" fill="{WALL}"/><path d="M0 330h800v170H0z" fill="#D9E0E7"/><path d="M120 60h190v210H120z" fill="{INK}"/>'
    + "".join(f'<path d="M{x} {y}h76v86h-76z" fill="#FFF3D1"/>' for x in (134, 220) for y in (74, 170)) + f'<path d="M250 350h240l130 130H380z" fill="{SUN}"/>'))
out("imagery/beams.svg", svg(800, 400, f'<rect width="800" height="400" fill="{BLUE}"/>' + "".join(f'<path d="M{x} 0h{w}l400 400h-{w}z" fill="#fff" opacity=".1"/>' for x, w in ((-260, 150), (-60, 60), (190, 220), (520, 90)))))

# the app's icons: 24 grid, 2 px line, square ends and corners like the window frame
ICONS = {
    "open": "M3 19V5h6l2 3h10v3M3 19l3-8h16l-3 8z", "save": "M12 3v12M7 10l5 5 5-5M4 20h16", "sun": "M8 12a4 4 0 1 0 8 0a4 4 0 1 0-8 0M12 2v3M12 19v3M2 12h3M19 12h3M5 5l2 2M17 17l2 2M19 5l-2 2M7 17l-2 2",
    "lamp": "M8 3h8l3 8H5zM12 11v9M8 20h8", "view": "M2 12c5-8 15-8 20 0c-5 8-15 8-20 0zM9 12a3 3 0 1 0 6 0a3 3 0 1 0-6 0", "size": "M4 9V4h5M15 4h5v5M20 15v5h-5M9 20H4v-5", "quality": "M4 18v-4M9.500 18v-7M15 18V8M20 18V4",
    "picture": "M3 4h18v16H3zM3 17l6-6 5 5 3-3 4 4", "close": "M5 5l14 14M19 5L5 19", "check": "M4 12l6 6L20 6", "chevron-down": "M5 9l7 7 7-7", "plus": "M12 4v16M4 12h16", "more": "M4 12h2M11 12h2M18 12h2", "warning": "M12 3L22 20H2zM12 10v4M12 16.500v1",
    "window-light": "M4 3h11v10H4zM9.500 3v10M4 8h11M11 16h6l4 5h-6z", "lantern": "M12 2v3M7 9l5-4 5 4zM8 9v9M16 9v9M5 20h14M12 12v4", "before-after": "M3 4h18v16H3zM15 4L9 20", "inside": "M3 21V10l9-7 9 7v11zM9 21v-8h6v8",
}
ICONS = {k: v.replace(".500", ".5") for k, v in ICONS.items()}
line = 'fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="butt" stroke-linejoin="miter"'
for n, d in ICONS.items():
    out(f"icons/{n}.svg", f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="24" height="24" {line}><path d="{d}"/></svg>\n')
out("icons/sprite.svg", '<svg xmlns="http://www.w3.org/2000/svg" style="display:none">' + "".join(f'<symbol id="{n}" viewBox="0 0 24 24" {line}><path d="{d}"/></symbol>' for n, d in ICONS.items()) + "</svg>\n")
