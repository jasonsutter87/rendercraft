//! What a surface is made of, from what it's called.
//!
//! The material's own name says most ("walnut", "castIron"). A material that is only a colour ("#bfd1d4", "dark blue") says
//! nothing, so then the names of the groups it's in do, from the nearest one out ("Window sink glass", "Pantry knob").

use crate::model::{Scene, Surface};
use sketchcraft::deadline;
use sketchcraft::model::Material;
use std::cell::RefCell;
use std::collections::HashMap;
use std::thread::LocalKey;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Kind {
    Glow,
    Mirror,
    Glass,
    Leather,
    Carpet,
    Cloth,
    Brass,
    Chrome,
    Iron,
    Metal,
    Wood,
    Ceramic,
    Stone,
    Concrete,
    Brick,
    Plaster,
    Leaf,
    Earth,
    Water,
    Skin,
    Rubber,
    /// paint under lacquer: a car's
    Gloss,
    Paint,
}
use Kind::*;

/// The first row with a word that fits wins, so the order matters: "glass door" is glass, "stone paint" is stone.
const MATERIALS: &[(Kind, &str)] = &[
    (Glow, "glow glowing emissive neon ember flame bulb led"),
    (Mirror, "mirror"),
    (Glass, "glass glazing windshield glazed pane"),
    (Leather, "leather suede"),
    (Carpet, "carpet rug"),
    (Cloth, "fabric cloth linen cotton velvet wool canvas upholstery textile curtain drape denim sage charcoal"),
    (Brass, "brass gold bronze copper"),
    (Chrome, "chrome stainless polished nickel silver"),
    (Iron, "iron blackened"),
    (Metal, "metal steel aluminium aluminum zinc tin galvanized rim"),
    (Wood, "wood oak walnut pine cedar teak birch maple cherry mahogany ply plywood bamboo timber lumber ash beech hardboard plank planks chipboard"),
    (Ceramic, "porcelain ceramic glaze tile tiles enamel"),
    (Stone, "marble granite quartz travertine terrazzo onyx stone slate limestone"),
    (Concrete, "concrete cement asphalt"),
    (Brick, "brick bricks"),
    (Plaster, "plaster drywall stucco ceiling wall walls"),
    (Leaf, "leaf leaves foliage plant grass hedge blossom cactus flower"),
    (Earth, "soil dirt mulch gravel sand terracotta clay bark"),
    (Water, "water"),
    (Skin, "skin"),
    (Rubber, "rubber plastic vinyl tire tyre"),
    (Paint, "paint painted"),
];

/// What a part is made of when its material is only a colour. Parts are named after what they sit on ("sink drawer pull"),
/// so a name is read from its last word back: the pull is a pull.
const PARTS: &[(Kind, &str)] = &[
    (Glass, "glass pane"),
    (Mirror, "mirror"),
    (Chrome, "knob pull handle faucet tap spout hinge lever"),
    (Iron, "grate burner"),
    (Cloth, "cushion sofa couch curtain curtains pillow upholstery blanket towel blind valance shade lampshade bedding duvet mattress armchair loveseat"),
    (Carpet, "rug carpet mat"),
    (Wood, "floor flooring tabletop shelf"),
    (Stone, "counter countertop worktop backsplash splash"),
    (Ceramic, "sink basin toilet bathtub tub vase bowl mug tile tiles"),
    (Plaster, "wall walls ceiling"),
    (Leaf, "leaf leaves plant foliage tree shrub hedge bouquet"),
    (Earth, "pot soil ground"),
    (Metal, "fridge refrigerator hood range oven dishwasher rim"),
    (Concrete, "driveway foundation slab walk sidewalk"),
    (Rubber, "tire tyre"),
    (Paint, "door cabinet panel drawer raise trim casing baseboard frame mullion box toe window crown"),
];

const COLOURS: &str = "white black grey gray red green blue yellow orange brown pink purple beige cream navy teal tan ivory dark light pale bright deep signal material color colour default";

/// "castIron", "Cast iron 02" -> cast, iron
pub fn words(name: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut before = ' ';
    for c in name.chars() {
        if c.is_alphabetic() {
            if !before.is_alphabetic() || (c.is_uppercase() && before.is_lowercase()) {
                out.push(String::new());
            }
            out.last_mut().unwrap().extend(c.to_lowercase());
        }
        before = c;
    }
    out
}

fn has(list: &str, word: &str) -> bool {
    list.split(' ').any(|w| w == word)
}

fn part(name: &str) -> Option<Kind> {
    let of = |w: &String| PARTS.iter().find(|(_, list)| has(list, w)).map(|(k, _)| *k);
    let words = words(name);
    if words.iter().any(|w| w == "led") {
        return Some(Glow);
    }
    // "Wall sink lower" is a wall, by the sink
    if words.first().is_some_and(|w| w == "wall") && words.last().and_then(of).is_none() {
        return Some(Plaster);
    }
    words.iter().rev().find_map(of)
}

/// What the surfaces of a model are made of. Those with the same material, colour and names are worked out once.
pub struct Kinds<'a> {
    from: &'a Scene,
    known: HashMap<(&'a str, [u32; 3], &'a [String]), Kind>,
}

impl<'a> Kinds<'a> {
    pub fn of(from: &'a Scene) -> Kinds<'a> {
        Kinds { from, known: HashMap::new() }
    }

    pub fn kind(&mut self, s: &'a Surface) -> Kind {
        let name = s.material.as_deref().unwrap_or_default();
        *self.known.entry((name, s.color.map(f32::to_bits), &s.names)).or_insert_with(|| {
            deadline::poll();
            kind_of(name, self.from.materials.get(name), s.color, &s.names)
        })
    }
}

/// For a material (its name, and what the file says about it) on a surface in the groups `names`.
pub fn kind_of(material: &str, props: Option<&Material>, color: [f32; 3], names: &[String]) -> Kind {
    if let Some(m) = props {
        if m.glass == Some(true) {
            return Glass;
        }
        if m.emission.is_some_and(|e| e > 0.0) || m.lamp.is_some_and(|l| l.lumens > 0.0) {
            return Glow;
        }
    }
    // a rug is woven from the same cloths as a sofa, but it isn't as fine
    let rug = names.iter().flat_map(|n| words(n)).any(|w| has("rug carpet doormat", &w));
    let called = if material.starts_with('#') { vec![] } else { words(material) };
    if !called.iter().all(|w| has(COLOURS, w)) {
        let clear = props.is_none_or(|m| m.glass != Some(false));
        if let Some((k, _)) = MATERIALS.iter().find(|(k, list)| (clear || *k != Glass) && called.iter().any(|w| has(list, w))) {
            let car = called.iter().any(|w| has("car vehicle automotive lacquer gloss glossy", w));
            return match k {
                Cloth if rug => Carpet,
                Paint if car => Gloss,
                _ => *k,
            };
        }
    }
    let (rough, metal) = (props.and_then(|m| m.roughness), props.and_then(|m| m.metalness));
    // (with a picture of where it's metal, the number alone doesn't say)
    let by_picture = props.and_then(|m| m.maps.as_ref()).is_some_and(|m| m.metalness.is_some());
    if metal.is_some_and(|m| m >= 0.5) && !by_picture {
        return if rough.is_some_and(|r| r < 0.25) { Chrome } else { Metal };
    }
    match names.iter().rev().find_map(|n| part(n)) {
        // a white refrigerator is enamelled, a grey one is steel
        Some(Metal) if !steely(color) => Paint,
        Some(k) => k,
        None => Paint,
    }
}

fn steely(c: [f32; 3]) -> bool {
    let (hi, lo) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2]));
    hi - lo < 0.08 && (0.3..0.86).contains(&hi)
}

/// Is it one thin layer that light comes through: a curtain, a lampshade, a leaf?
pub fn thin(kind: Kind, names: &[String]) -> bool {
    match kind {
        Leaf => true,
        Cloth | Paint => once(&SHEERS, names, |names| names.iter().flat_map(|n| words(n)).any(|w| has("curtain curtains drape drapes sheer shade lampshade blind valance lantern", &w))),
        _ => false,
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Fitting {
    /// a shade with room for a bulb in it
    Shade,
    /// the end of a desk lamp's arm, or of a spotlight
    Head,
    /// let into the ceiling, or flat against it
    Ceiling,
}

/// Does a name say it's a light?
pub fn says_light(name: &str) -> bool {
    words(name).iter().any(|w| has("lamp light lights lantern chandelier pendant sconce downlight spotlight floorlamp tablelamp candle candles flame fire led neon", w))
}

/// `of(names)`, worked out once for the same names: every triangle of a tree is called the same.
fn once<T: Copy + 'static>(known: &'static LocalKey<RefCell<HashMap<Vec<String>, T>>>, names: &[String], of: impl FnOnce(&[String]) -> T) -> T {
    known.with_borrow_mut(|k| {
        if let Some(t) = k.get(names) {
            return *t;
        }
        if k.len() >= MOST_KNOWN {
            k.clear();
        }
        let t = of(names);
        k.insert(names.to_vec(), t);
        t
    })
}

/// So many answers are kept.
const MOST_KNOWN: usize = 10_000;

thread_local! {
    static LAMPS: RefCell<HashMap<Vec<String>, Option<Fitting>>> = RefCell::default();
    static SHEERS: RefCell<HashMap<Vec<String>, bool>> = RefCell::default();
    static FLOORS: RefCell<HashMap<Vec<String>, bool>> = RefCell::default();
}

/// Do any of the names say it's a floor?
pub fn says_floor(names: &[String]) -> bool {
    once(&FLOORS, names, |names| names.iter().flat_map(|n| words(n)).any(|w| w.starts_with("floor") && w != "floorlamp"))
}

/// Is this where the light of a lamp comes from?
pub fn lamp(names: &[String]) -> Option<Fitting> {
    once(&LAMPS, names, find_lamp)
}

fn find_lamp(names: &[String]) -> Option<Fitting> {
    let last = words(names.last()?);
    let all: Vec<String> = names.iter().flat_map(|n| words(n)).collect();
    let any = |of: &[String], list| of.iter().any(|w| has(list, w));
    if !any(&all, "lamp light lights lantern chandelier pendant sconce downlight spotlight floorlamp tablelamp") || any(&all, "switch tail traffic car shower") {
        return None;
    }
    if any(&last, "head") {
        return Some(Fitting::Head);
    }
    if any(&all, "head") {
        return None;
    }
    if any(&last, "shade lampshade globe") {
        return Some(Fitting::Shade);
    }
    (any(&last, "light lights downlight spotlight") && any(&last, "can recessed ceiling pot down spot downlight spotlight")).then_some(Fitting::Ceiling)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(material: &str) -> Kind {
        kind_of(material, None, [0.5; 3], &[])
    }
    fn part_of(names: &[&str]) -> Kind {
        kind_of("#bfd1d4", None, [0.5; 3], &names.iter().map(|n| n.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn names_come_apart() {
        assert_eq!(words("castIron"), ["cast", "iron"]);
        assert_eq!(words("Stainless steel 02"), ["stainless", "steel"]);
        assert_eq!(words("TV stand"), ["tv", "stand"]);
    }

    #[test]
    fn the_materials_name_says_it() {
        for (name, kind) in [("walnut", Wood), ("oak floor", Wood), ("castIron", Iron), ("darkGlass", Glass), ("brass", Brass), ("linen", Cloth), ("Stainless steel", Chrome), ("porcelain", Ceramic), ("Quartz", Stone), ("wall paint", Plaster), ("paintedWhite", Paint), ("Car paint", Gloss), ("Car tire", Rubber), ("signalRed", Paint), ("", Paint)] {
            assert_eq!(named(name), kind, "{name}");
        }
    }

    #[test]
    fn a_plain_colour_is_what_its_group_is() {
        for (name, kind) in [("Window sink glass", Glass), ("Sink run 1 drawer pull", Chrome), ("Wall sink lower", Plaster), ("Nook west wall stub", Plaster), ("Floor", Wood), ("Window sink mullion", Paint), ("Sink run 2 door panel", Paint), ("Counter U", Stone)] {
            assert_eq!(part_of(&[name]), kind, "{name}");
        }
        assert_eq!(part_of(&["Sofa", "Seat"]), Cloth);
        assert_eq!(kind_of("walnut", None, [0.5; 3], &["Sofa".into(), "Leg".into()]), Wood);
        assert_eq!(kind_of("dark blue", None, [0.1, 0.1, 0.4], &["Sofa".into()]), Cloth);
    }

    #[test]
    fn a_white_fridge_is_not_steel() {
        let fridge = ["Refrigerator".to_string()];
        assert_eq!((kind_of("", None, [0.94, 0.94, 0.93], &fridge), kind_of("", None, [0.7; 3], &fridge)), (Paint, Metal));
    }

    #[test]
    fn lamps_are_lit_in_their_shades() {
        let of = |names: &[&str]| lamp(&names.iter().map(|n| n.to_string()).collect::<Vec<_>>());
        assert_eq!(of(&["Floor lamp", "Lamp", "Shade"]), Some(Fitting::Shade));
        assert_eq!(of(&["Chandelier shade"]), Some(Fitting::Shade));
        assert_eq!(of(&["Can light"]), Some(Fitting::Ceiling));
        assert_eq!((of(&["Floor lamp", "Lamp", "Pole"]), of(&["Window", "Shade"]), of(&["Car headlight"])), (None, None, None));
        assert_eq!((of(&["Desk lamp", "Head"]), of(&["Car", "Head light"]), of(&["Bed", "Head"])), (Some(Fitting::Head), None, None));
    }

    #[test]
    fn light_comes_through_curtains_not_sofas() {
        assert!(thin(Cloth, &["Curtains".into(), "Panel".into()]) && thin(Cloth, &["Floor lamp".into(), "Shade".into()]) && !thin(Cloth, &["Sofa".into()]));
    }
}
