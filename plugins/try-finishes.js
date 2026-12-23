/*plugin
{
  "name": "try-finishes",
  "version": "1.0",
  "description": "One picture of a view for each ready-made material you name, laid on one surface of the model: to choose a floor, a worktop or a wall.",
  "inputs": [
    { "name": "model", "kind": "text", "label": "Model", "required": true, "help": "the model's file" },
    { "name": "surface", "kind": "text", "label": "Surface", "required": true, "help": "a material of the model, as scene_info lists it (rendercraft run, {\"cmd\": \"scene_info\", ...})" },
    { "name": "finishes", "kind": "text", "label": "Finishes", "default": "Light oak, Walnut, Painted pine", "help": "ready-made materials, with commas between" },
    { "name": "view", "kind": "text", "label": "View", "default": "", "help": "the model's first view if you don't say" },
    { "name": "folder", "kind": "text", "label": "Folder", "default": ".", "help": "a folder that is there already" }
  ]
}
*/
// The same picture again and again, with only that surface changed. The model's file is never touched.
const info = rendercraft.run({ cmd: "scene_info", model: inputs.model });
const surface = info.materials.find((m) => m.name.toLowerCase() === inputs.surface.trim().toLowerCase());
if (!surface) throw new Error('there is no material called "' + inputs.surface + '"; there is: ' + info.materials.map((m) => m.name).join(", "));
const made = [];
for (const finish of inputs.finishes.split(",").map((f) => f.trim()).filter((f) => f)) {
    const to = inputs.folder + "/" + surface.name.replace(/[^A-Za-z0-9 _-]/g, "-") + " " + finish.replace(/[^A-Za-z0-9 _-]/g, "-") + ".png";
    const picture = { cmd: "render_picture", materials: [{ name: surface.name, ready: finish }], quality: "draft", save_to: to };
    if (inputs.view) picture.view = inputs.view;
    rendercraft.run(picture);
    rendercraft.log(finish + ": " + to);
    made.push(to);
}
return { pictures: made };
