"""What grows, stands and shines in the example: the commands' words for it."""
import json, math, random
r = random.Random(7); G = -.155
bush, walk = json.load(open("bushes.json")), json.load(open("walk.json"))
P = []
def tree(x, y, s, kind="tree-broadleaf", t=None): P.append({"kind": kind, "at": [x, y, G], "turn": r.uniform(0, 360) if t is None else t, "scale": round(s, 2)})
# planes and elms in the strips, their crowns meeting over the street
for x in (-50, -39.5, -29, -18, -7.2, 13.4, 24, 35, 46): tree(x, -11.2, r.uniform(1.95, 2.2))
for x in (-46, -34, -21.5, -7, 6, 20.5, 33, 45): tree(x, -23.7, r.uniform(1.95, 2.2))
# behind the houses, and in the gardens
for x, y, s in ((-9, 19, 1.7), (3, 23, 1.9), (15, 18, 1.6), (-24, 20, 1.8), (28, 21, 1.8), (-36, 14, 1.7), (40, 12, 1.7), (-12, 32, 2), (10, 34, 2), (-30, 33, 2), (26, 35, 2), (-48, 28, 2), (48, 28, 2)): tree(x, y, s)
tree(-9.0, -3.0, .95, "tree-birch"); tree(-9.6, 9, .9, "tree-pine")
for x, y, s in ((-9, -51, 1.8), (12, -52, 1.9), (-30, -50, 1.8), (32, -50, 1.8)): tree(x, y, s)
for x, y, s in ((-64, -17, 2.2), (-66, -8, 2.2), (-65, -27, 2.2), (-72, -20, 2.3), (62, -17, 2.2), (64, -8, 2.2), (63, -27, 2.2), (-58, 10, 2.1), (-20, 44, 2.3), (0, 46, 2.3), (20, 46, 2.3)): tree(x, y, s)
# bushes under the flowers, boxwoods and ornamental grass
for x, y, w, t in bush: P.append({"kind": "shrub", "at": [x, y, G], "turn": r.uniform(0, 360), "scale": round(t / 1.02, 2)})
for x, y, s in ((-7.3, 1.3, .9), (-7.5, 3, 1.2), (-7.4, 5, 1.1), (7.2, -1.1, .5), (-17, -.4, .8), (-19, -.4, .9), (-24, -.4, .8), (-25.8, -.4, .9), (17, -.7, .9), (18.5, -.7, .8), (25, -.7, 1.0), (27, -.7, .8), (-.75, .5, .7), (-2.1, .5, .75)): P.append({"kind": "shrub", "at": [x, y, G], "turn": r.uniform(0, 360), "scale": s})
off = lambda d: [[round(x + d, 2), round(y, 2), G] for x, y in walk[2:-1]]
rows = [{"path": off(-.98), "kinds": ["hedge"], "size": .36, "spacing": .4}, {"path": off(.98), "kinds": ["hedge"], "size": .36, "spacing": .4},
    {"path": [[-10.6, -8.2, G], [-10.6, 14, G]], "kinds": ["hedge"], "size": .8, "spacing": 1}, {"path": [[11.3, -4, G], [11.3, 16, G]], "kinds": ["hedge"], "size": 1.1, "spacing": 1},
    {"path": [[-30, -8.1, G], [-22, -8.1, G]], "kinds": ["hedge"], "size": .6, "spacing": .6}, {"path": [[14, -8.1, G], [30, -8.1, G]], "kinds": ["hedge"], "size": .55, "spacing": .6},
    {"path": [[-28, -26.9, G], [-9, -26.9, G]], "kinds": ["hedge"], "size": .6, "spacing": .6}, {"path": [[2, -26.9, G], [18, -26.9, G]], "kinds": ["hedge"], "size": .6, "spacing": .6}]
cover = [{"at": [x, y, G], "mix": "lawn", "thick": 1, "tall": t} for x, y, t in ((-4, -6, .7), (-20, -6, .7), (20, -6, .75), (8.5, -4, .7), (-20, -11, .75), (0, -11.9, .75), (15, -11, .75), (-15, -28, .8), (-30, -23, .8), (10, -23, .8))]
json.dump({"props": P, "rows": rows, "cover": cover}, open("green.json", "w"))
print(len(P), "things")
