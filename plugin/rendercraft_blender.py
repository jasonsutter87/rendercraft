"""RenderCraft Live-Sync Add-on for Blender 4.x"""
bl_info = {
    "name": "RenderCraft Live Sync",
    "author": "RenderCraft",
    "version": (1, 0, 0),
    "blender": (4, 0, 0),
    "location": "View3D > Sidebar > RenderCraft",
    "description": "Export and live-sync Blender scenes to RenderCraft (Baked 3D & Realistic)",
    "category": "Render",
}

import bpy
import os
import subprocess
import tempfile

class RENDERCRAFT_OT_sync(bpy.types.Operator):
    bl_idname = "rendercraft.sync"
    bl_label = "Sync to RenderCraft"

    def execute(self, context):
        out = os.path.join(tempfile.gettempdir(), "blender_live.obj")
        bpy.ops.wm.obj_export(filepath=out, export_materials=True)
        self.report({'INFO'}, f"Synced scene to {out}")
        return {'FINISHED'}

class RENDERCRAFT_PT_panel(bpy.types.Panel):
    bl_label = "RenderCraft"
    bl_idname = "RENDERCRAFT_PT_panel"
    bl_space_type = 'VIEW_3D'
    bl_region_type = 'UI'
    bl_category = 'RenderCraft'

    def draw(self, context):
        self.layout.operator("rendercraft.sync")

def register():
    bpy.utils.register_class(RENDERCRAFT_OT_sync)
    bpy.utils.register_class(RENDERCRAFT_PT_panel)

def unregister():
    bpy.utils.unregister_class(RENDERCRAFT_PT_panel)
    bpy.utils.unregister_class(RENDERCRAFT_OT_sync)
