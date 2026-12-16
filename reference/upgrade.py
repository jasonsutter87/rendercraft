"""The same exported room, step by step closer to a photo. No geometry is added or changed.
   blender -b --factory-startup --python upgrade.py -- STEP out.png [samples]
   STEP 2: rounded edges   3: + materials   4: + light"""
import bpy, json, math, pathlib, sys
from mathutils import Vector

HERE = pathlib.Path(__file__).resolve().parent.parent
step, png, *rest = sys.argv[sys.argv.index("--") + 1:]
step, samples = int(step), int(rest[0]) if rest else 192
cfg = json.loads((HERE / "scene/view.json").read_text())

bpy.ops.wm.read_factory_settings(use_empty=True)
bpy.ops.import_scene.gltf(filepath=str(HERE / "scene/room.glb"))
scene = bpy.context.scene

# The export drops SketchCraft's material names, so they are matched by their order here. In the app they'd be known.
NAMES = ["iron", "soil", "leaf", "fabric", "walnut", "rug", "glass", "oak", "terracotta", "red", "brass", "print", "wall", "linen", "white", "ceiling", "porcelain", "glow", "floor"]
mats = {}
for i, n in enumerate(NAMES[:-1]):
    mats[n] = bpy.data.materials[f"Material_{i}"]
mats["floor"] = bpy.data.materials["oak floor"]

class Mat:
    def __init__(s, m):
        s.t = m.node_tree; s.n, s.l = s.t.nodes, s.t.links
        s.bsdf = next(x for x in s.n if x.type == "BSDF_PRINCIPLED")
        s.out = next(x for x in s.n if x.type == "OUTPUT_MATERIAL")
    def new(s, kind, **inputs):
        x = s.n.new(kind)
        for k, v in inputs.items(): x.inputs[k.replace("_", " ")].default_value = v
        return x
    def set(s, **k):
        for a, v in k.items(): s.bsdf.inputs[a.replace("_", " ")].default_value = v
    def picture(s, file, size, turn=(0, 0, 0)):
        """a surface picture laid from three sides, at its real size"""
        c = s.new("ShaderNodeTexCoord"); m = s.new("ShaderNodeMapping")
        m.inputs["Scale"].default_value = (1 / size,) * 3; m.inputs["Rotation"].default_value = turn
        t = s.new("ShaderNodeTexImage"); t.image = bpy.data.images.load(str(HERE / "reference/textures" / file), check_existing=True)
        t.projection, t.projection_blend = "BOX", 0.2
        s.l.new(c.outputs["Object"], m.inputs["Vector"]); s.l.new(m.outputs["Vector"], t.inputs["Vector"])
        return t
    def grey(s, t):
        g = s.new("ShaderNodeRGBToBW"); s.l.new(t.outputs["Color"], g.inputs["Color"]); return g.outputs["Val"]
    def bump(s, value, depth, strength=1.0):
        b = s.new("ShaderNodeBump", Strength=strength, Distance=depth); s.l.new(value, b.inputs["Height"])
        was = s.bsdf.inputs["Normal"].links
        if was: s.l.new(was[0].from_socket, b.inputs["Normal"])
        s.l.new(b.outputs["Normal"], s.bsdf.inputs["Normal"])
    def ramp(s, value, lo, hi, a, b):
        r = s.new("ShaderNodeMapRange", From_Min=lo, From_Max=hi, To_Min=a, To_Max=b); s.l.new(value, r.inputs["Value"]); return r.outputs["Result"]
    def tint(s, value, lo, hi, a, b):
        """the material's own colour, varied by a value"""
        col = tuple(s.bsdf.inputs["Base Color"].default_value)
        v = s.ramp(value, lo, hi, a, b); mul = s.new("ShaderNodeVectorMath"); mul.operation = "SCALE"
        mul.inputs[0].default_value = col[:3]; s.l.new(v, mul.inputs["Scale"]); s.l.new(mul.outputs[0], s.bsdf.inputs["Base Color"])
    def noise(s, scale, detail=4.0):
        c = s.new("ShaderNodeTexCoord"); x = s.new("ShaderNodeTexNoise", Scale=scale, Detail=detail)
        s.l.new(c.outputs["Object"], x.inputs["Vector"]); return x.outputs[0]

M = {k: Mat(m) for k, m in mats.items()}

# ---- 2: every hard edge catches light, as real ones do. In the shader: the model stays as it is -------------------
SOFT = {"fabric": 0.018, "terracotta": 0.006, "porcelain": 0.006, "white": 0.003, "walnut": 0.003, "oak": 0.003, "iron": 0.002, "wall": 0.004, "rug": 0.004}
for k, r in SOFT.items():
    e = M[k].new("ShaderNodeBevel", Radius=r); e.samples = 8
    M[k].l.new(e.outputs["Normal"], M[k].bsdf.inputs["Normal"])

# ---- 3: what each thing is made of ---------------------------------------------------------------------------------
if step >= 3:
    f = M["fabric"]; g = f.grey(f.picture("Fabric030.jpg", 0.45))
    f.tint(g, 0.052, 0.155, 0.6, 1.4); f.bump(f.noise(7.0, 2.0), 0.02, 0.35); f.bump(g, 0.004)
    f.set(Roughness=0.95, Sheen_Weight=0.35, Sheen_Roughness=0.4, Specular_IOR_Level=0.25)
    r = M["rug"]; g = r.grey(r.picture("Carpet016.jpg", 0.8)); r.tint(g, 0.1, 0.8, 0.5, 1.25); r.bump(g, 0.008); r.set(Roughness=1.0, Sheen_Weight=0.4, Specular_IOR_Level=0.1)
    for k, file in (("walnut", "Wood051.jpg"), ("oak", "Wood049.jpg")):
        w = M[k]; g = w.grey(w.picture(file, 0.8, (0, 0, math.pi / 2))); w.tint(g, 0.1, 0.7, 0.45, 1.3); w.bump(g, 0.0004)
        w.l.new(w.ramp(g, 0.1, 0.7, 0.5, 0.32), w.bsdf.inputs["Roughness"]); w.set(Coat_Weight=0.15, Coat_Roughness=0.25)
    fl = M["floor"]; t = next(x for x in fl.n if x.type == "TEX_IMAGE"); g = fl.grey(t); fl.bump(g, 0.0015)
    hs = fl.new("ShaderNodeHueSaturation", Saturation=0.72, Value=0.85); fl.l.new(t.outputs["Color"], hs.inputs["Color"]); fl.l.new(hs.outputs["Color"], fl.bsdf.inputs["Base Color"])
    wear = fl.noise(2.5); mix = fl.new("ShaderNodeMath"); mix.operation = "MULTIPLY"
    fl.l.new(fl.ramp(g, 0.1, 0.7, 0.55, 0.3), mix.inputs[0]); fl.l.new(fl.ramp(wear, 0.3, 0.7, 0.8, 1.25), mix.inputs[1]); fl.l.new(mix.outputs[0], fl.bsdf.inputs["Roughness"])
    for k in ("wall", "ceiling"):
        M[k].bump(M[k].noise(90.0, 3.0), 0.0012, 0.35); M[k].bump(M[k].noise(1.6, 2.0), 0.006, 0.2); M[k].set(Roughness=0.8)
    M["brass"].set(Roughness=0.22); M["brass"].tint(M["brass"].noise(30), 0.3, 0.7, 0.85, 1.05)
    M["iron"].set(Metallic=0.0, Roughness=0.42); M["iron"].bump(M["iron"].noise(400), 0.0003, 0.4)
    M["porcelain"].set(Coat_Weight=1.0, Coat_Roughness=0.03); M["red"].set(Roughness=0.25, Coat_Weight=0.4, Subsurface_Weight=0.05)
    M["leaf"].set(Roughness=0.4); M["terracotta"].bump(M["terracotta"].noise(60), 0.001, 0.5)
    # cloth lets light through: curtains and lampshades
    c = M["linen"]; g = c.grey(c.picture("Fabric061.jpg", 0.25)); c.tint(g, 0.2, 0.8, 0.8, 1.1); c.bump(g, 0.0006)
    tr = c.new("ShaderNodeBsdfTranslucent"); tr.inputs["Color"].default_value = (0.9, 0.87, 0.8, 1); mx = c.new("ShaderNodeMixShader", Fac=0.45)
    c.l.new(c.bsdf.outputs[0], mx.inputs[1]); c.l.new(tr.outputs[0], mx.inputs[2]); c.l.new(mx.outputs[0], c.out.inputs["Surface"])
    # window glass: clear to the light, so the sun comes in
    w = M["glass"]; cl = w.new("ShaderNodeBsdfTransparent"); gl = w.new("ShaderNodeBsdfGlossy", Roughness=0.0); fr = w.new("ShaderNodeFresnel", IOR=1.45); mx = w.new("ShaderNodeMixShader")
    w.l.new(fr.outputs[0], mx.inputs[0]); w.l.new(cl.outputs[0], mx.inputs[1]); w.l.new(gl.outputs[0], mx.inputs[2]); w.l.new(mx.outputs[0], w.out.inputs["Surface"])
    M["glow"].set(Emission_Strength=25.0)

# ---- the camera, where SketchCraft's view is --------------------------------------------------------------------------
eye, target = Vector(cfg["eye"]), Vector(cfg["target"])
cam = bpy.data.objects.new("View", bpy.data.cameras.new("View")); scene.collection.objects.link(cam); scene.camera = cam
cam.data.sensor_fit, cam.data.angle_y, cam.data.clip_start = "VERTICAL", math.radians(cfg["fov"]), 0.01
cam.location, cam.rotation_euler = eye, (target - eye).to_track_quat("-Z", "Y").to_euler()

# ---- light ----------------------------------------------------------------------------------------------------------
world = bpy.data.worlds.new("Sky"); scene.world = world; world.use_nodes = True
wn, wl = world.node_tree.nodes, world.node_tree.links
sky = wn.new("ShaderNodeTexSky"); sky.sky_type, sky.sun_disc = "NISHITA", False
bg = wn["Background"]; wl.new(sky.outputs[0], bg.inputs["Color"])
def light(name, kind, at=(0, 0, 0), **k):
    d = bpy.data.lights.new(name, kind)
    for a, v in k.items(): setattr(d, a, v)
    o = bpy.data.objects.new(name, d); scene.collection.objects.link(o); o.location = at; return o
if step < 4:  # as the app has it today
    to_sun = Vector(cfg["sun"]); light("Sun", "SUN", energy=2.0, angle=math.radians(0.6)).rotation_euler = (-to_sun).to_track_quat("-Z", "Y").to_euler()
    bg.inputs["Strength"].default_value = 0.15
    scene.view_settings.exposure = math.log2(cfg["exposure"])
else:
    az, alt = math.radians(298), math.radians(27)
    to_sun = Vector((math.sin(az) * math.cos(alt), math.cos(az) * math.cos(alt), math.sin(alt)))
    light("Sun", "SUN", energy=9.0, angle=math.radians(1.0), color=(1.0, 0.92, 0.82)).rotation_euler = (-to_sun).to_track_quat("-Z", "Y").to_euler()
    bg.inputs["Strength"].default_value = 0.9
    for y in (1.3, 3.35):  # tell Cycles where the daylight comes in: much less noise, no extra light
        p = light("Window", "AREA", (-0.16, y, 1.46), shape="RECTANGLE", size=1.22, size_y=1.5); p.data.cycles.is_portal = True
        p.rotation_euler = Vector((1, 0, 0)).to_track_quat("-Z", "Y").to_euler()
    for at, watts in (((1.3, 4.4, 1.45), 7.0), ((4.15, 4.25, 0.97), 4.5)):
        light("Bulb", "POINT", at, energy=watts, shadow_soft_size=0.035, color=(1.0, 0.8, 0.58))
    scene.view_settings.exposure = 0.75
    scene.view_settings.look = "AgX - Medium High Contrast"
    cam.data.dof.use_dof, cam.data.dof.focus_distance, cam.data.dof.aperture_fstop = True, 3.6, 5.6
el = max(-1, min(1, to_sun.z)); sky.sun_elevation, sky.sun_rotation = math.asin(el), math.atan2(to_sun.x, to_sun.y)
bpy.ops.mesh.primitive_plane_add(size=200, location=(2, 3, -0.5 if step >= 4 else -0.102))
gm = bpy.data.materials.new("Ground"); gm.use_nodes = True; bpy.context.active_object.data.materials.append(gm)
gm.node_tree.nodes["Principled BSDF"].inputs["Base Color"].default_value = (0.2, 0.27, 0.12, 1) if step >= 4 else (0.55, 0.55, 0.52, 1)

# ---- Cycles ---------------------------------------------------------------------------------------------------------
scene.render.engine = "CYCLES"; cy = scene.cycles
cy.samples, cy.use_denoising, cy.use_adaptive_sampling = samples, True, True
cy.max_bounces, cy.diffuse_bounces, cy.transparent_max_bounces, cy.sample_clamp_indirect = 12, 8, 16, 8.0
p = bpy.context.preferences.addons["cycles"].preferences
try:
    p.compute_device_type = "METAL"; p.get_devices()
    for d in p.devices: d.use = True
    cy.device = "GPU"
except Exception as e: print("CPU:", e)
scene.render.resolution_x, scene.render.resolution_y = cfg["width"], cfg["height"]
scene.render.filepath = str(pathlib.Path(png).resolve()); scene.render.image_settings.file_format = "PNG"
bpy.ops.render.render(write_still=True)
if step == 4: bpy.ops.wm.save_as_mainfile(filepath=str(HERE / "out/room.blend"), compress=True)
