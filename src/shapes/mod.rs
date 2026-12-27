//! The starter library of things to place: people, plants and furniture, as plain triangles. Furniture comes from SketchCraft's
//! Warehouse (CC0), made into a shape the way any model is; plants, grass and people are made here, the same on every machine.

#![allow(dead_code)]

mod furniture;
pub use furniture::of_model;
mod grass;
mod land;
mod leaf;
mod mesh;
mod people;
mod plants;
mod pots;
mod rng;
mod sdf;
mod textures;
#[cfg(test)]
pub mod sheet;
#[cfg(test)]
mod tests;

use crate::trace::{Mat, Picture};
use glam::{Vec2, Vec3};

pub use grass::{thinned, DENSITIES, grass_part, grass_tile, groundcover_part, litter_part, TILE_PARTS};
pub use land::{land, Form, Heights, ROCKY};
pub use people::{walking, STRIDE};
pub use textures::noise;

/// A thing that can be placed: metres, z up, standing on z = 0 at the origin, its front facing -Y.
pub struct Shape {
    /// counter-clockwise seen from outside
    pub tris: Vec<[Vec3; 3]>,
    /// smooth where it is round
    pub normals: Vec<[Vec3; 3]>,
    /// zeros where there's no picture
    pub uv: Vec<[Vec2; 3]>,
    /// into `mats`, one per triangle
    pub mat: Vec<u32>,
    pub mats: Vec<Mat>,
    /// `Mat::picture` and the other maps index into this
    pub pictures: Vec<Picture>,
    /// for the quick sketch view: a stand-in of at most `MOST_ROUGH` triangles, with a flat linear colour each
    pub rough: Vec<([Vec3; 3], Vec3)>,
}

/// The most triangles a stand-in has.
pub const MOST_ROUGH: usize = 800;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Group {
    People,
    Plants,
    Furniture,
}

impl Group {
    pub const ALL: [Group; 3] = [Group::People, Group::Plants, Group::Furniture];

    pub fn name(self) -> &'static str {
        match self {
            Group::People => "People",
            Group::Plants => "Plants",
            Group::Furniture => "Furniture",
        }
    }
}

pub struct Entry {
    /// kept in people's files: never changes
    pub id: &'static str,
    pub name: &'static str,
    pub group: Group,
    /// how tall it is, as made (metres)
    pub height: f32,
    /// the most triangles it comes to
    pub budget: usize,
    /// `walking` has a figure of it
    pub walks: bool,
}

const fn entry(id: &'static str, name: &'static str, group: Group, height: f32, budget: usize, walks: bool) -> Entry {
    Entry { id, name, group, height, budget, walks }
}

/// Every thing in the library. Ids are kept in people's files, so they must never change (they may be added to).
pub const LIBRARY: &[Entry] = &[
    entry("person-man", "Man", Group::People, 1.80, 20_000, true),
    entry("person-woman", "Woman", Group::People, 1.68, 20_000, true),
    entry("person-man-broad", "Man, broad", Group::People, 1.82, 20_000, true),
    entry("person-woman-slim", "Woman, slim", Group::People, 1.74, 20_000, true),
    entry("person-child", "Child", Group::People, 1.15, 20_000, false),
    entry("person-man-sitting", "Man, sitting", Group::People, 1.35, 20_000, false),
    entry("person-woman-sitting", "Woman, sitting", Group::People, 1.28, 20_000, false),
    entry("tree-broadleaf", "Tree, broadleaf", Group::Plants, 10.0, 150_000, false),
    entry("tree-birch", "Tree, birch", Group::Plants, 9.0, 150_000, false),
    entry("tree-olive", "Tree, olive", Group::Plants, 5.0, 150_000, false),
    entry("tree-pine", "Pine", Group::Plants, 13.5, 150_000, false),
    entry("tree-pine-young", "Pine, young", Group::Plants, 5.0, 150_000, false),
    entry("hedge", "Hedge", Group::Plants, 1.2, 30_000, false),
    entry("shrub", "Shrub", Group::Plants, 1.1, 30_000, false),
    entry("plant-potted", "Potted plant", Group::Plants, 1.5, 30_000, false),
    entry("grass-ornamental", "Ornamental grass", Group::Plants, 1.2, 30_000, false),
    entry("sofa", "Sofa", Group::Furniture, 0.85, 60_000, false),
    entry("armchair", "Armchair", Group::Furniture, 0.85, 60_000, false),
    entry("desk-chair", "Desk chair", Group::Furniture, 0.9, 60_000, false),
    entry("coffee-table", "Coffee table", Group::Furniture, 0.45, 60_000, false),
    entry("desk", "Desk", Group::Furniture, 0.75, 60_000, false),
    entry("dining-table", "Dining table", Group::Furniture, 0.75, 60_000, false),
    entry("bookshelf", "Bookshelf", Group::Furniture, 1.8, 60_000, false),
    entry("rug", "Rug", Group::Furniture, 0.012, 60_000, false),
    entry("bed", "Bed", Group::Furniture, 1.0, 60_000, false),
    entry("bench-outdoor", "Bench, outdoor", Group::Furniture, 0.8, 60_000, false),
];

/// The thing with this id, made now (quickly: well under a second). The same every time.
pub fn make(id: &str) -> Option<Shape> {
    let e = LIBRARY.iter().find(|e| e.id == id)?;
    match e.group {
        Group::People => people::person(id),
        Group::Plants => plants::plant(id),
        Group::Furniture => furniture::piece(id),
    }
}
