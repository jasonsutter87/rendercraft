"""RenderCraft's raccoon, engraved in the same hand as SketchCraft's beaver (its brand/beaver.py: same curves, same fur strokes).
A lit lantern in the teeth: the beaver builds it, the raccoon lights it. Plain Python, seeded, so the lines never change by themselves."""
import math
import random
import re

INK, PAPER, BLUE, SUN, SUN_DARK, TIN = "#15131c", "#f8f3e6", "#2B55A0", "#FFC94D", "#D9971F", "#C9D0D8"


def catmull(points, steps=14):
    """A smooth closed curve through `points`."""
    out = []
    n = len(points)
    for i in range(n):
        p0, p1, p2, p3 = points[(i - 1) % n], points[i], points[(i + 1) % n], points[(i + 2) % n]
        for s in range(steps):
            t = s / steps
            t2, t3 = t * t, t * t * t
            out.append(tuple(0.5 * ((2 * p1[k]) + (-p0[k] + p2[k]) * t + (2 * p0[k] - 5 * p1[k] + 4 * p2[k] - p3[k]) * t2 + (-p0[k] + 3 * p1[k] - 3 * p2[k] + p3[k]) * t3) for k in (0, 1)))
    return out


def inside(poly, x, y):
    c = False
    j = len(poly) - 1
    for i in range(len(poly)):
        xi, yi = poly[i]
        xj, yj = poly[j]
        if (yi > y) != (yj > y) and x < (xj - xi) * (y - yi) / (yj - yi + 1e-12) + xi:
            c = not c
        j = i
    return c


def path_d(pts, close=True):
    d = "M" + " L".join(f"{x:.1f} {y:.1f}" for x, y in pts)
    return d + ("Z" if close else "")


def ellipse_pts(cx, cy, rx, ry, rot=0.0, n=40):
    c, s = math.cos(rot), math.sin(rot)
    return [(cx + rx * math.cos(2 * math.pi * k / n) * c - ry * math.sin(2 * math.pi * k / n) * s, cy + rx * math.cos(2 * math.pi * k / n) * s + ry * math.sin(2 * math.pi * k / n) * c) for k in range(n)]


def polyline(pts, w, color=INK):
    d = "M" + " ".join(f"{x:.0f} {y:.0f}" for x, y in pts)
    return f'<path d="{d}" fill="none" stroke="{color}" stroke-width="{w:.1f}" stroke-linecap="round" stroke-linejoin="round"/>'


def fill(p,c,w=0,s=INK): return f'<path d="{path_d(p)}" fill="{c}"'+(f' stroke="{s}" stroke-width="{w}" stroke-linejoin="round"' if w else '')+'/>'


def clamp(v): return max(0.,min(1.,v))


def fur(rng,poly,tone,flow,keep=lambda x,y:True,gap=8.5,color=INK,wid=1.):
    out=[];y=20.
    while y<1010:
        x=20.+rng.random()*gap
        while x<960:
            jx,jy=x+rng.uniform(-3,3),y+rng.uniform(-3,3)
            if inside(poly,jx,jy) and keep(jx,jy):
                t=clamp(tone(jx,jy))
                if rng.random()<.06+.94*t**1.5:
                    L=(18+30*t)*rng.uniform(.75,1.25);pts=[(jx,jy)];px,py=jx,jy
                    for _ in range(3):
                        a=flow(px,py);px+=math.cos(a)*L/3;py+=math.sin(a)*L/3
                        if not inside(poly,px,py): break
                        pts.append((px,py))
                    if len(pts)>2: out.append(polyline(pts,(.6+1.9*t)*wid,color))
            x+=gap*rng.uniform(.85,1.15)
        y+=gap*.9
    return out


def rim(curve,y,w=8):
    """The outline of an ear down to where it grows out of the head."""
    n=len(curve);i=next(k for k in range(n) if curve[k-1][1]>y>=curve[k][1]);o=[]
    while curve[i%n][1]<=y and len(o)<n: o.append(curve[i%n]);i+=1
    return polyline(o,w)


def tufts(rng,curve,a,b,flow,n=46,c=INK):
    o=[]
    for k in range(n):
        x,y=curve[int(len(curve)*(a+(b-a)*k/n))];f=flow(x,y);L=rng.uniform(10,24);o.append(polyline([(x-math.cos(f)*4,y-math.sin(f)*4),(x+math.cos(f)*L+6,y+math.sin(f)*L)],1.9,c))
    return o


def compact(art):
    """Neighbouring hairs of one colour and width become one path: same picture, a third of the file."""
    hair = re.compile(r'<path d="([^"]*)" fill="none" stroke="([^"]*)" stroke-width="([^"]*)" stroke-linecap="round" stroke-linejoin="round"/>')
    out, run, at = [], {}, 0

    def flush():
        for (c, w), d in run.items():
            out.append(f'<path d="{"".join(d)}" fill="none" stroke="{c}" stroke-width="{w}" stroke-linecap="round" stroke-linejoin="round"/>')
        run.clear()

    for m in hair.finditer(art):
        if m.start() != at or any(c != m[2] for c, _ in run):
            flush()
            out.append(art[at:m.start()])
        run.setdefault((m[2], m[3]), []).append(m[1])
        at = m.end()
    flush()
    return "".join(out) + art[at:]


def raccoon(seed=5,gap=8.5):
    r=random.Random(seed);g=[]
    H=catmull([(112,500),(142,452),(226,420),(300,352),(366,274),(470,222),(590,220),(692,276),(764,380),(816,520),(864,700),(896,860),(910,1010),(236,1010),(232,880),(256,770),(292,700),(268,640),(190,600),(126,556)])
    ear=catmull([(560,256),(566,160),(618,104),(684,120),(716,192),(706,290),(640,320)],10);ein=catmull([(590,250),(598,178),(632,140),(672,158),(686,212),(672,276),(628,290)],10);far=catmull([(388,268),(386,190),(420,142),(470,150),(500,220),(450,258)],10)
    mask=catmull([(196,448),(290,384),(390,352),(480,372),(560,440),(604,540),(560,586),(470,566),(390,508),(290,486)],12)
    flow=lambda x,y:(lambda a,t:a*(1-t)+(math.pi/2-.25)*t)(math.atan2(y-500,x-120),clamp((x-400)/420)*.95+clamp((y-560)/260)*.6)
    def tone(x,y):
        t=.12+.4*(x-160)/700+.5*(y-240)/800+.35*max(0,(x-(580+(y-200)*.35))/250)
        if y>640 and x<520: t+=.2*clamp((y-640)/120)
        if (x-250)**2/150**2+(y-545)**2/62**2<1: t=.06
        return t
    g+=[fill(far,PAPER,7),fill(catmull([(410,250),(412,196),(436,170),(464,180),(474,226)],8),INK),fill(H,PAPER)]
    g+=fur(r,H,tone,flow,gap=gap);g.append(fill(H,'none',9))
    g+=[fill(ear,PAPER),fill(ein,INK)]+fur(r,ear,lambda x,y:.45+.4*(x>650),lambda x,y:-1.3,lambda x,y:not inside(ein,x,y),gap=gap)+[rim(ear,262)]+fur(r,catmull([(566,268),(640,300),(704,276),(716,330),(640,350),(560,310)]),lambda x,y:.5,flow,gap=gap)
    # white bands over and under the mask
    g+=[fill(mask,INK)]
    for k in range(90):
        x,y=mask[int(len(mask)*k/90)];f=flow(x,y);L=r.uniform(14,34);g.append(polyline([(x,y),(x+math.cos(f)*L,y+math.sin(f)*L)],4))
    up=[(x,y) for x,y in mask[int(len(mask)*.06):int(len(mask)*.44)]]
    for k in range(70):
        x,y=up[int(len(up)*k/70)];y-=r.uniform(12,36);f=flow(x,y);L=r.uniform(26,46)
        if inside(H,x-8,y-14): g.append(polyline([(x,y),(x+math.cos(f)*L,y+math.sin(f)*L)],6,PAPER))
    g+=tufts(r,H,.36,.62,flow)
    e=ellipse_pts(352,432,27,25);g+=[fill(e,PAPER),fill(ellipse_pts(350,433,21,20),'#3A2410'),fill(ellipse_pts(348,433,12,13),INK),f'<circle cx="341" cy="424" r="6.5" fill="#fff"/>']
    nose=catmull([(96,496),(112,460),(152,450),(186,468),(176,506),(126,522)],10);g+=[fill(nose,INK),polyline([(120,474),(144,466),(164,470)],4.5,PAPER),polyline([(140,520),(150,562),(214,584),(290,574),(336,546)],5.5)]
    for k in range(5): a=math.pi+.2-k*.14;L=r.uniform(120,155);g.append(polyline([(196+math.cos(a)*L*s/8,520+k*8+math.sin(a)*L*s/8+(s/8)**2*16) for s in range(9)],2.2))
    # a lantern, by its wire
    cx,cy=212,748;[g.append(f'<path d="M{cx-74} {cy-60}C{cx-84} {cy-150} {cx-40} {cy-172} {cx} {cy-172}S{cx+84} {cy-150} {cx+74} {cy-60}" fill="none" stroke="{c}" stroke-width="{w}"/>') for c,w in ((INK,15),(TIN,6))]
    g+=[fill([(cx-40,cy-92),(cx+40,cy-92),(cx+70,cy-52),(cx-70,cy-52)],TIN,6),fill([(cx-58,cy-52),(cx+58,cy-52),(cx+72,cy+30),(cx+58,cy+112),(cx-58,cy+112),(cx-72,cy+30)],SUN,6),fill(catmull([(cx,cy-20),(cx+26,cy+42),(cx+16,cy+82),(cx-16,cy+82),(cx-26,cy+42)],8),'#FFF3D1',4,SUN_DARK),polyline([(cx-24,cy-52),(cx-34,cy+30),(cx-24,cy+112)],4),polyline([(cx+24,cy-52),(cx+34,cy+30),(cx+24,cy+112)],4),fill([(cx-76,cy+112),(cx+76,cy+112),(cx+84,cy+152),(cx-84,cy+152)],TIN,6)]
    g.append(fill([(184,574),(216,582),(204,622)],'#fff',5))
    return compact(''.join(g))


def small():
    """The cut for 48 px and under, on a 32 grid: mask, eye, nose, lantern, and nothing else."""
    return (
        f'<path d="M11.2 10.6C10.6 6.2 12 4.2 14 4.2S16.8 5.6 17.3 8.4z" fill="{INK}"/>'
        f'<path d="M4.6 15.8C7.2 13.6 9.2 12.6 11 10.4C13.4 7.8 17 7 20.4 8C25 9.4 27.6 14 28.6 19.6L31 33H12.6C12.4 28.4 13.4 25.6 13 23.4C10.6 22.6 7 21.4 5.2 19.6Z" fill="{PAPER}"/>'
        f'<path d="M18.6 9.6C18.4 5.2 20 2.8 22.4 3S26.2 6.6 25.2 11.4Z" fill="{PAPER}"/><path d="M20.6 8.6C20.6 6 21.4 4.9 22.5 5S24.2 7 23.7 9.7Z" fill="{INK}"/>'
        f'<path d="M7.6 14.8C10 12.2 13.4 10.8 16.4 11.6C19.8 12.6 21.8 16 21.6 19C19.6 20.6 16.6 20 14.2 18.2C12 16.7 9.8 16.2 7.6 14.8Z" fill="{INK}"/><circle cx="13" cy="14.6" r="1.350" fill="#fff"/>'
        f'<path d="M3 15.6C3.2 13.8 6.6 13.6 6.9 15.6C7.1 17.4 3 17.8 3 15.6Z" fill="{INK}"/>'
        f'<path d="M6.6 22.2C6.6 19.2 11 19.2 11 22.2" fill="none" stroke="{TIN}" stroke-width="1.3"/><path d="M5.2 22H12.4L13.2 25.4L12.4 29H5.2L4.4 25.4Z" fill="{SUN}" stroke="{INK}" stroke-width="1"/>')
