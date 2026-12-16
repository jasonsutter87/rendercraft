import unittest
from rendercraft import reader


def square(group=None, **more):
    return {
        "vertices": {str(i): {"p": p, "group": group} for i, p in enumerate([[0, 0, 0], [2, 0, 0], [2, 1, 0], [0, 1, 0]], 1)},
        "edges": {"9": {"a": 2, "b": 1, "group": group, "soft": True}},
        "faces": {"5": {"outer": [1, 2, 3, 4], "material": "oak", "group": group}},
        "materials": {"oak": {"color": [0.5, 0.4, 0.3]}}, **more,
    }


class Reader(unittest.TestCase):
    def test_a_group_knows_the_names_above_it(self):
        m = reader.read(square(7, groups={"6": {"name": "Sofa"}, "7": {"name": "Seat", "parent": 6}}))
        self.assertEqual([p.names for p in m.pieces], [("Sofa", "Seat")])
        self.assertEqual(m.pieces[0].mesh.faces[0][0], [0, 1, 2, 3])
        self.assertEqual(m.pieces[0].mesh.soft, {(0, 1)})

    def test_hidden_things_stay_out(self):
        self.assertEqual(reader.read(square(7, groups={"6": {"name": "a", "hidden": True}, "7": {"name": "b", "parent": 6}})).pieces, [])
        self.assertEqual(reader.read(square(7, groups={"7": {"name": "b", "tag": "off"}}, tags={"off": False})).pieces, [])

    def test_groups_that_hold_each_other_do_not_hang(self):
        reader.read(square(7, groups={"6": {"name": "a", "parent": 7}, "7": {"name": "b", "parent": 6}}))

    def test_a_component_is_one_mesh_in_many_places(self):
        move = lambda x: [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, x, 0, 0, 1]
        m = reader.read({"definitions": {"1": {"name": "Window", "model": square()}}, "instances": {"2": {"def": 1, "name": "", "transform": move(1)}, "3": {"def": 1, "name": "Left", "transform": move(5)}}})
        a, b = m.pieces
        self.assertIs(a.mesh, b.mesh)
        self.assertEqual((a.names, b.names, b.matrix[12]), (("Window",), ("Left",), 5))
        self.assertIn("oak", m.materials)

    def test_a_picture_lies_at_its_real_size(self):
        d = square()
        d["materials"]["oak"]["texture"] = {"data": "", "width": 0.5, "height": 2}
        uv = reader.read(d).pieces[0].mesh.faces[0][3]
        width = [max(p[i] for p in uv) - min(p[i] for p in uv) for i in (0, 1)]
        self.assertEqual(sorted(width), [1.0, 2.0])  # 1 m over 0.5 m, or 2 m over 2 m... whichever way it runs
