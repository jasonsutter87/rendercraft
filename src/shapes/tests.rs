use super::sheet;
use super::*;
use crate::trace::Card;
use glam::Vec3;
use std::path::PathBuf;

/// Where the contact sheets go: the folder in SHAPES_OUT.
fn out() -> Option<PathBuf> {
    let dir = PathBuf::from(std::env::var("SHAPES_OUT").ok()?);
    std::fs::create_dir_all(&dir).unwrap();
    Some(dir)
}

/// Which things to draw: the ids in SHAPES_ONLY (comma between), or everything of the group.
fn wanted(group: Group) -> Vec<&'static str> {
    let only = std::env::var("SHAPES_ONLY").unwrap_or_default();
    LIBRARY.iter().filter(|e| e.group == group && (only.is_empty() || only.split(',').any(|o| o == e.id))).map(|e| e.id).collect()
}

fn portraits(group: Group, ground: Vec3) {
    let (Some(dir), Ok(card)) = (out(), Card::open()) else { return println!("no folder or no graphics card: not drawn") };
    let (size, samples) = (std::env::var("SHAPES_SIZE").ok().and_then(|s| s.parse().ok()).unwrap_or(300), std::env::var("SHAPES_SAMPLES").ok().and_then(|s| s.parse().ok()).unwrap_or(48));
    for id in wanted(group) {
        let s = make(id).unwrap();
        sheet::portrait(&card, &s, size, samples, ground).save(dir.join(format!("{id}.png"))).unwrap();
    }
}

#[test]
#[ignore = "draws on the graphics card; set SHAPES_OUT to a folder"]
fn contact_sheet_of_furniture() {
    portraits(Group::Furniture, Vec3::splat(0.3));
}

#[test]
#[ignore = "draws on the graphics card; set SHAPES_OUT to a folder"]
fn contact_sheet_of_people() {
    portraits(Group::People, Vec3::splat(0.3));
}

#[test]
#[ignore = "draws on the graphics card; set SHAPES_OUT to a folder"]
fn contact_sheet_of_plants() {
    portraits(Group::Plants, Vec3::new(0.06, 0.1, 0.03));
}
