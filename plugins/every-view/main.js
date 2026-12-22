// Every view of the model, by day, at dusk and at night: one picture of each, called "VIEW day.png", "VIEW dusk.png", ...
const model = rendercraft.run({ cmd: "open_model", model: inputs.model });
const width = Math.round(inputs.size / 2) * 2;
const size = [width, Math.round(width * 9 / 16 / 2) * 2];
// (what a file may be called: no slashes or the like)
const plain = (name) => name.replace(/[^A-Za-z0-9 _-]/g, "-").trim() || "view";
const made = [];
for (const view of model.views) {
    for (const time of ["day", "dusk", "night"]) {
        const to = inputs.folder + "/" + plain(view.name) + " " + time + ".png";
        rendercraft.run({ cmd: "render_picture", view: view.name, time, size, quality: inputs.quality, save_to: to, replace: inputs.replace });
        rendercraft.log("saved " + to);
        made.push(to);
    }
}
return { pictures: made };
