//! Whether a project's values are ones the builder can hold.
//!
//! A project is data the builder interprets, and serde accepts any number or
//! string of the right type. Not every such value is one the code it reaches
//! can take: a negative screen size, a table of 2⁶⁴ rows, a font size of
//! zero, a tree nested deeper than a file can hold. [`validate`] is the one
//! statement of what the builder requires, and returns every problem it finds.
//!
//! It runs on a project read from a file, on a project about to be written,
//! and on every edit before the edit is committed (`crate::edit`), so the
//! project in memory is always one that draws, saves, and loads back. The
//! inspector's editors clamp to the same [`Bounds`] it checks.
//!
//! Each rule guards a precondition some code has, or keeps a number where
//! `f32` arithmetic on it stays exact. A value that is merely unusual passes.

use std::collections::{HashMap, HashSet};
use std::fmt;

use lumina::{Color, Dimension, MaterialConfig};

use crate::canvas::MAX_ZOOM;
use crate::description::{
    BorderColors, ColorValue, ComponentDef, ComponentId, ComponentPropKind, ComponentPropValue,
    Edges, EventAction, MaterialRef, NodeStyle, Project, RepeaterBinding, SCHEMA_VERSION, Screen,
    ScreenPresentation, SheetDetent, ValidationRule, ValidationType, Widget, WidgetNode,
    component_expanded_widget_counts, count_component_slots, detect_component_cycle,
    state_variant_name, validate_component_ident, validate_state_name,
};

// =============================================================================
// Limits
// =============================================================================

/// The largest magnitude a number in a project may have: 2²⁴, the last point
/// at which `f32` tells neighbouring whole numbers apart. Past it a pixel
/// position or a step of one is lost to rounding. Holding every number under
/// it also keeps sums and products of them (a zoomed length, a range's span)
/// finite: `f32` overflows near 3.4 × 10³⁸.
pub const MAX_MAGNITUDE: f32 = 16_777_216.0;

/// The most rows of placeholder data a table may show on the canvas. The
/// canvas rebuilds on every edit and lists a table's rows each time, at
/// 8 bytes and about 6 ns a row (10 million rows: 57 ms, debug build, Apple
/// M4, 2026-11-14). 10,000 rows is 80 KB and about 60 µs, under 1% of a
/// 60 Hz frame; the table draws only the rows inside its viewport, so more
/// would not be seen.
pub const MAX_TABLE_ROWS: usize = 10_000;

/// The most widgets one screen may draw on the canvas, counting every copy a
/// repeater previews. A copy is built again on each rebuild, at about 5 µs
/// (100,000 copies of a label: 0.54 s, debug build, Apple M4, 2026-11-14).
/// 10,000 is about 50 ms, half of the 100 ms within which an edit still
/// feels immediate. Nested repeaters multiply, so the bound is on the
/// screen's total and not on any one repeater's count.
pub const MAX_PREVIEW_WIDGETS: usize = 10_000;

/// The deepest JSON a project file may nest: serde_json stops reading at 128
/// open arrays and objects, so 127 is the most a file can hold and still load.
const MAX_JSON_DEPTH: usize = 127;

/// JSON levels above a screen's root widget: the project, its `screens`
/// array, and the screen.
const JSON_LEVELS_ABOVE_ROOT: usize = 3;

/// JSON levels a widget opens below its own object, at most: `widget`, its
/// `columns` array, and a column. Style (`style`, then a per-side `padding`
/// or a `width`) and events (`events`, then an action) open two.
const JSON_LEVELS_IN_NODE: usize = 3;

/// JSON levels between a custom widget's object and one of its property
/// values: `widget` and `properties`.
const JSON_LEVELS_ABOVE_PROPERTY: usize = 2;

/// JSON levels opened by an inline material on a node: `style` → `material` →
/// `value` → `config` → `backdrop` → `ramp` → `from` array.
const JSON_LEVELS_INLINE_MATERIAL: usize = 7;

/// How deep a tree of ordinary widgets may nest, the root counting as one.
/// A widget at depth `d` has its object at JSON level
/// `JSON_LEVELS_ABOVE_ROOT + 2d - 1` (each level of the tree adds a
/// `children` array and an object), and the deepest widget still has to fit
/// what it opens itself.
pub const MAX_TREE_DEPTH: usize =
    (MAX_JSON_DEPTH + 1 - JSON_LEVELS_ABOVE_ROOT - JSON_LEVELS_IN_NODE) / 2;

// =============================================================================
// Bounds
// =============================================================================

/// The inclusive range a number may lie in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bounds {
    pub min: f32,
    pub max: f32,
}

impl Bounds {
    pub const fn new(min: f32, max: f32) -> Self {
        Self { min, max }
    }

    /// Whether `value` lies in the range. No range holds NaN.
    pub fn contains(self, value: f32) -> bool {
        value >= self.min && value <= self.max
    }

    /// The same range with its lower end raised to `min`, for an editor that
    /// offers less than a file may hold.
    pub fn at_least(self, min: f32) -> Self {
        Self {
            min: self.min.max(min),
            ..self
        }
    }

    fn holds_count(self, count: usize) -> bool {
        // usize to f64 rounds only above 2⁵³, far past any count's bound.
        let count = count as f64;
        count >= f64::from(self.min) && count <= f64::from(self.max)
    }
}

/// Any number: a length that may be negative (a margin), or a value with no
/// unit (a slider's).
pub const NUMBER: Bounds = Bounds::new(-MAX_MAGNITUDE, MAX_MAGNITUDE);

/// A number that cannot be negative: a radius, a border, a flex factor.
pub const NON_NEGATIVE: Bounds = Bounds::new(0.0, MAX_MAGNITUDE);

/// A fraction: an opacity, a split ratio, a progress value.
pub const UNIT: Bounds = Bounds::new(0.0, 1.0);

/// A screen's width or height in logical pixels. The canvas clamps its pan
/// to the artboard's extent, which needs that extent positive, and one pixel
/// is the smallest screen there is. The upper end keeps the artboard within
/// [`MAX_MAGNITUDE`] at the canvas's highest zoom.
pub const SCREEN_SIZE: Bounds = Bounds::new(1.0, MAX_MAGNITUDE / MAX_ZOOM);

/// Sheet detent fraction bounds (must be positive and at most full height).
pub const DETENT_FRACTION: Bounds = Bounds::new(0.01, 1.0);

/// Window control (traffic-light) logical-point inset bounds from the top-left corner.
pub const TRAFFIC_LIGHT_INSET: Bounds = Bounds::new(0.0, 512.0);

/// Material brightness and rim brightness adjustment bounds.
pub const BRIGHTNESS: Bounds = Bounds::new(-1.0, 1.0);

/// Material refraction index of refraction (matches `lumina`'s `Material::displacement` clamp).
pub const DISPLACEMENT_IOR: Bounds = Bounds::new(1.0, 3.0);

/// Material fill gradient angle in degrees.
pub const FILL_ANGLE: Bounds = Bounds::new(-360.0, 360.0);

/// Material specular sharpness exponent.
pub const SPECULAR_POWER: Bounds = Bounds::new(0.5, 256.0);

/// Material Fresnel rim intensity (matches `lumina`'s `Material::fresnel` clamp).
pub const FRESNEL_INTENSITY: Bounds = Bounds::new(0.0, 2.0);

/// Texture mask Gaussian blur radius in logical pixels (matches `lumina::MAX_MASK_BLUR_RADIUS`).
pub const MASK_BLUR_RADIUS: Bounds = Bounds::new(0.0, lumina::MAX_MASK_BLUR_RADIUS);

/// Perspective camera distance in logical pixels (`>= 1.0`).
pub const PERSPECTIVE: Bounds = Bounds::new(1.0, MAX_MAGNITUDE);

/// 3D Euler rotation angle in degrees.
pub const ROTATION_DEG: Bounds = Bounds::new(-3600.0, 3600.0);

/// 3D Z-axis depth translation in logical pixels.
pub const TRANSLATE_Z: Bounds = Bounds::new(-MAX_MAGNITUDE, MAX_MAGNITUDE);

/// Theme spring bounce within `lumina`'s `(-1.0, 1.0]` spring domain at 2-decimal precision.
pub const SPRING_BOUNCE: Bounds = Bounds::new(-0.99, 1.0);

/// Flow-graph card coordinate bounds (x or y in Flow canvas space).
const FLOW_COORD: Bounds = Bounds::new(-100_000.0, 100_000.0);

/// A font size in logical pixels. Text shaping panics on a size of zero and
/// does not return for a negative one, and below one pixel there is nothing
/// to draw. lumina's glyph atlases are at most 4096 pixels on a side, so
/// text set larger could never be drawn whole.
pub const FONT_SIZE: Bounds = Bounds::new(1.0, 4096.0);

/// Decimal places a number input shows. The smallest positive `f32` is
/// 1.4 × 10⁻⁴⁵, so 45 places reach the first digit of any `f32` and further
/// places are noise. (Formatting itself panics past 65,535.)
pub const PRECISION: Bounds = Bounds::new(0.0, 45.0);

/// Rows of placeholder data in a table: see [`MAX_TABLE_ROWS`].
pub const TABLE_ROWS: Bounds = Bounds::new(0.0, MAX_TABLE_ROWS as f32);

/// Copies of its template a repeater previews: see [`MAX_PREVIEW_WIDGETS`].
pub const PREVIEW_COUNT: Bounds = Bounds::new(0.0, MAX_PREVIEW_WIDGETS as f32);

/// Lines of text a text area is tall. A line is at most [`FONT_SIZE`]'s
/// 4096 pixels, so 4096 lines keep the area's height within
/// [`MAX_MAGNITUDE`].
pub const TEXT_AREA_ROWS: Bounds = Bounds::new(0.0, MAX_MAGNITUDE / FONT_SIZE.max);

// =============================================================================
// Problems
// =============================================================================

/// One value the builder cannot hold, and where it is.
#[derive(Debug, Clone, PartialEq)]
pub struct Problem {
    /// The screen the value belongs to, and the widget when it is a
    /// widget's: `Screen “Main”, Table “Orders”`.
    pub place: String,
    /// The widget's id, by which its entry can be found in the project file.
    pub id: Option<String>,
    /// What is wrong with the value and what would be right.
    pub issue: String,
}

impl Problem {
    /// The problem without the widget's id, for a reader looking at the
    /// widget and not at the file.
    pub fn in_brief(&self) -> String {
        format!("{}: {}", self.place, self.issue)
    }
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.id {
            Some(id) => write!(f, "{} (id {id}): {}", self.place, self.issue),
            None => write!(f, "{}: {}", self.place, self.issue),
        }
    }
}

/// Every problem [`validate`] found in a project. Never empty.
#[derive(Debug, Clone, PartialEq)]
pub struct InvalidProject {
    pub problems: Vec<Problem>,
}

/// Problems an error message spells out before it counts the rest: a dialog
/// is read, not scrolled.
const PROBLEMS_LISTED: usize = 8;

impl fmt::Display for InvalidProject {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, problem) in self.problems.iter().take(PROBLEMS_LISTED).enumerate() {
            if i > 0 {
                writeln!(f)?;
            }
            write!(f, "{problem}")?;
        }
        let unlisted = self.problems.len().saturating_sub(PROBLEMS_LISTED);
        if unlisted > 0 {
            write!(f, "\n\u{2026}and {unlisted} more.")?;
        }
        Ok(())
    }
}

impl std::error::Error for InvalidProject {}

// =============================================================================
// Validation
// =============================================================================

/// Checks every value in `project`, returning all the problems found.
pub fn validate(project: &Project) -> Result<(), InvalidProject> {
    let mut problems = Vec::new();

    if project.version != SCHEMA_VERSION {
        let issue = if project.version > SCHEMA_VERSION {
            format!(
                "it is in format {}, written by a newer Lumina Builder; this one reads format {SCHEMA_VERSION}",
                project.version
            )
        } else {
            format!(
                "it is in format {}, which is no longer read; this Lumina Builder reads format {SCHEMA_VERSION}",
                project.version
            )
        };
        problems.push(Problem {
            place: "The project".to_string(),
            id: None,
            issue,
        });
    }

    for (name, def) in &project.materials {
        let place = format!("Material \u{201C}{name}\u{201D}");
        let mut on_material = Checker {
            place: &place,
            id: None,
            problems: &mut problems,
        };
        if name.trim().is_empty() {
            on_material.report("a named material cannot have an empty name");
        }
        on_material.material_config("material", &def.config);
    }

    for (name, &val) in &project.tokens.spacing {
        let place = format!("Spacing token \u{201C}{name}\u{201D}");
        let mut on_tok = Checker {
            place: &place,
            id: None,
            problems: &mut problems,
        };
        if name.trim().is_empty() {
            on_tok.report("a spacing token cannot have an empty name");
        }
        on_tok.number("value", val, NON_NEGATIVE);
    }

    for (name, &val) in &project.tokens.radii {
        let place = format!("Radius token \u{201C}{name}\u{201D}");
        let mut on_tok = Checker {
            place: &place,
            id: None,
            problems: &mut problems,
        };
        if name.trim().is_empty() {
            on_tok.report("a radius token cannot have an empty name");
        }
        on_tok.number("value", val, NON_NEGATIVE);
    }

    for (name, &val) in &project.tokens.opacity {
        let place = format!("Opacity token \u{201C}{name}\u{201D}");
        let mut on_tok = Checker {
            place: &place,
            id: None,
            problems: &mut problems,
        };
        if name.trim().is_empty() {
            on_tok.report("an opacity token cannot have an empty name");
        }
        on_tok.number("value", val, UNIT);
    }

    for (event, toast) in &project.toast_reactions {
        let place = format!("Toast reaction \u{201C}{event}\u{201D}");
        let mut on_toast = Checker {
            place: &place,
            id: None,
            problems: &mut problems,
        };
        on_toast.number("duration_secs", toast.duration_secs, NON_NEGATIVE);
    }

    {
        let mut on_project = Checker {
            place: "The project",
            id: None,
            problems: &mut problems,
        };
        on_project.number(
            "breakpoints.compact",
            project.breakpoints.compact,
            SCREEN_SIZE,
        );
        on_project.number(
            "breakpoints.expanded",
            project.breakpoints.expanded,
            SCREEN_SIZE,
        );
        if project.breakpoints.compact.is_finite()
            && project.breakpoints.expanded.is_finite()
            && project.breakpoints.compact >= project.breakpoints.expanded
        {
            on_project.report(format!(
                "breakpoints.compact ({}) must be strictly less than breakpoints.expanded ({})",
                project.breakpoints.compact, project.breakpoints.expanded
            ));
        }
        on_project.number("artboard_gap", project.artboard_gap, NON_NEGATIVE);
        if let Some([mw, mh]) = project.min_window_size {
            on_project.number("min_window_size.width", mw, SCREEN_SIZE);
            on_project.number("min_window_size.height", mh, SCREEN_SIZE);
        }
        if let Some([ix, iy]) = project.window_chrome.traffic_light_inset {
            on_project.number(
                "window_chrome.traffic_light_inset.x",
                ix,
                TRAFFIC_LIGHT_INSET,
            );
            on_project.number(
                "window_chrome.traffic_light_inset.y",
                iy,
                TRAFFIC_LIGHT_INSET,
            );
        }
    }

    let mut artboard_ids = HashSet::new();
    for artboard in &project.artboards {
        let place = format!("Artboard \u{201C}{}\u{201D}", artboard.name);
        let mut on_ab = Checker {
            place: &place,
            id: None,
            problems: &mut problems,
        };
        if artboard.name.trim().is_empty() {
            on_ab.report("an artboard cannot have an empty name");
        }
        if artboard.id.trim().is_empty() {
            on_ab.report("an artboard cannot have an empty id");
        } else if !artboard_ids.insert(artboard.id.as_str()) {
            on_ab
                .report("it shares its id with another artboard; every artboard id must be unique");
        }
        on_ab.number("width", artboard.width, SCREEN_SIZE);
        on_ab.number("height", artboard.height, SCREEN_SIZE);
        if let Some([ax, ay]) = artboard.position {
            on_ab.number("position.x", ax, FLOW_COORD);
            on_ab.number("position.y", ay, FLOW_COORD);
        }
    }

    for preset in &project.custom_presets {
        let place = format!("Custom preset \u{201C}{}\u{201D}", preset.name);
        let mut on_preset = Checker {
            place: &place,
            id: None,
            problems: &mut problems,
        };
        if preset.name.trim().is_empty() {
            on_preset.report("a custom preset cannot have an empty name");
        }
        on_preset.number("width", preset.width, SCREEN_SIZE);
        on_preset.number("height", preset.height, SCREEN_SIZE);
    }

    let mut ids = HashSet::new();
    let comp_expanded = component_expanded_widget_counts(&project.components);

    if let Some(cycle) = detect_component_cycle(&project.components) {
        problems.push(Problem {
            place: "Components".to_string(),
            id: None,
            issue: format!(
                "circular component reference ({}); components cannot contain themselves",
                cycle.join(" \u{2192} ")
            ),
        });
    }

    let mut comp_ids: HashSet<&str> = HashSet::new();
    let mut comp_names: HashSet<String> = HashSet::new();
    for comp in &project.components {
        check_component(
            comp,
            &mut comp_ids,
            &mut comp_names,
            &mut ids,
            &comp_expanded,
            &mut problems,
        );
    }

    for screen in &project.screens {
        check_screen(screen, &mut ids, &comp_expanded, &mut problems);
    }

    if problems.is_empty() {
        Ok(())
    } else {
        Err(InvalidProject { problems })
    }
}

fn check_component<'a>(
    comp: &'a ComponentDef,
    comp_ids: &mut HashSet<&'a str>,
    comp_names: &mut HashSet<String>,
    ids: &mut HashSet<&'a str>,
    comp_expanded: &HashMap<ComponentId, usize>,
    problems: &mut Vec<Problem>,
) {
    let place = format!("Component \u{201C}{}\u{201D}", comp.name);
    {
        let mut on_comp = Checker {
            place: &place,
            id: None,
            problems: &mut *problems,
        };
        if comp.id.0.trim().is_empty() {
            on_comp.report("a component cannot have an empty id");
        } else if !comp_ids.insert(comp.id.0.as_str()) {
            on_comp.report(
                "it shares its id with another component; every component id must be unique",
            );
        }
        let trimmed_name = comp.name.trim();
        if trimmed_name.is_empty() {
            on_comp.report("a component cannot have an empty name");
        } else if !comp_names.insert(trimmed_name.to_ascii_lowercase()) {
            on_comp.report(format!(
                "component name \u{201C}{trimmed_name}\u{201D} duplicates another component"
            ));
        }
        on_comp.number("width", comp.width, SCREEN_SIZE);
        on_comp.number("height", comp.height, SCREEN_SIZE);

        let mut prop_names = HashSet::new();
        for prop in &comp.props {
            if let Err(reason) = validate_component_ident(&prop.name) {
                on_comp.report(format!(
                    "prop \u{201C}{}\u{201D} is invalid: {reason}",
                    prop.name
                ));
            } else if !prop_names.insert(prop.name.as_str()) {
                on_comp.report(format!(
                    "prop \u{201C}{}\u{201D} is declared more than once",
                    prop.name
                ));
            }
            match &prop.kind {
                ComponentPropKind::F32 {
                    default,
                    min,
                    max,
                    step,
                } => {
                    let prefix = format!("props.{}", prop.name);
                    on_comp.number(&format!("{prefix}.default"), *default, NUMBER);
                    on_comp.optional(&format!("{prefix}.min"), *min, NUMBER);
                    on_comp.optional(&format!("{prefix}.max"), *max, NUMBER);
                    on_comp.optional(&format!("{prefix}.step"), *step, NON_NEGATIVE);
                    if let (Some(lo), Some(hi)) = (*min, *max)
                        && lo.is_finite()
                        && hi.is_finite()
                        && lo > hi
                    {
                        on_comp.report(format!("{prefix} min ({lo}) exceeds max ({hi})"));
                    }
                }
                ComponentPropKind::Color { default } => {
                    on_comp.color(&format!("props.{}.default", prop.name), Some(default));
                }
                ComponentPropKind::Enum { options, .. } => {
                    if options.is_empty() {
                        on_comp.report(format!(
                            "enum prop \u{201C}{}\u{201D} must declare at least one option",
                            prop.name
                        ));
                    }
                }
                ComponentPropKind::String { .. }
                | ComponentPropKind::Bool { .. }
                | ComponentPropKind::Icon { .. }
                | ComponentPropKind::Image { .. } => {}
            }
        }

        let mut event_names = HashSet::new();
        for ev in &comp.events {
            if let Err(reason) = validate_component_ident(&ev.name) {
                on_comp.report(format!(
                    "event \u{201C}{}\u{201D} is invalid: {reason}",
                    ev.name
                ));
            } else if !event_names.insert(ev.name.as_str()) {
                on_comp.report(format!(
                    "event \u{201C}{}\u{201D} is declared more than once",
                    ev.name
                ));
            }
        }

        let slot_count = count_component_slots(&comp.root);
        if slot_count > 1 {
            on_comp.report(format!(
                "it contains {slot_count} ComponentSlot widgets; a component can have at most one ComponentSlot"
            ));
        }
    }

    check_widget_tree(&place, &comp.root, ids, comp_expanded, problems);
}

fn check_screen<'a>(
    screen: &'a Screen,
    ids: &mut HashSet<&'a str>,
    comp_expanded: &HashMap<ComponentId, usize>,
    problems: &mut Vec<Problem>,
) {
    let place = format!("Screen \u{201C}{}\u{201D}", screen.name);
    let mut on_screen = Checker {
        place: &place,
        id: None,
        problems: &mut *problems,
    };
    on_screen.number("width", screen.width, SCREEN_SIZE);
    on_screen.number("height", screen.height, SCREEN_SIZE);
    if let Some([fx, fy]) = screen.flow_position {
        on_screen.number("flow_position.x", fx, FLOW_COORD);
        on_screen.number("flow_position.y", fy, FLOW_COORD);
    }
    on_screen.presentation("presentation", &screen.presentation);
    if screen.is_window() {
        if screen.is_start {
            on_screen.report("a Window screen cannot be the start screen");
        }
        if screen.is_shell {
            on_screen.report("a Window screen cannot be the shared layout shell");
        }
    }

    check_widget_tree(&place, &screen.root, ids, comp_expanded, problems);
}

fn check_widget_tree<'a>(
    container_place: &str,
    root: &'a WidgetNode,
    ids: &mut HashSet<&'a str>,
    comp_expanded: &HashMap<ComponentId, usize>,
    problems: &mut Vec<Problem>,
) {
    // The walk keeps its own stack: a tree being checked may be deeper than
    // the limit it is checked against.
    let mut preview_widgets: usize = 0;
    let mut pending = vec![(root, 1_usize, 1_usize)];
    while let Some((node, depth, copies)) = pending.pop() {
        let extra = match &node.widget {
            Widget::ComponentInstance { component_id, .. } => {
                comp_expanded.get(component_id).copied().unwrap_or(1)
            }
            _ => 1,
        };
        preview_widgets = preview_widgets.saturating_add(copies.saturating_mul(extra));

        let place = format!("{container_place}, {}", describe(node));
        let mut on_node = Checker {
            place: &place,
            id: Some(&node.id.0),
            problems: &mut *problems,
        };
        if !ids.insert(node.id.0.as_str()) {
            on_node.report("it shares its id with another widget; every id must be unique");
        }
        on_node.depth(node, depth);
        on_node.widget(&node.widget);
        on_node.style(&node.style);
        for (class, ov) in &node.responsive {
            let prefix = format!("responsive.{}", class.label().to_ascii_lowercase());
            on_node.optional(&format!("{prefix}.gap"), ov.gap, NON_NEGATIVE);
            on_node.optional(&format!("{prefix}.split_ratio"), ov.split_ratio, UNIT);
            on_node.style(&ov.style);
        }
        if let Some(repeater) = &node.repeater {
            on_node.repeater(repeater);
        }
        on_node.validation_rules(&node.validation);
        for (ev, action) in &node.events {
            if let EventAction::PresentOverlay {
                presentation: Some(pres),
                ..
            } = action
            {
                on_node.presentation(&format!("events.{ev}.presentation"), pres);
            }
        }

        let mut seen_state_variants: HashSet<String> = HashSet::new();
        for state_name in node.states.keys() {
            if let Err(reason) = validate_state_name(state_name) {
                on_node.report(format!(
                    "state \u{201C}{state_name}\u{201D} is invalid: {reason}"
                ));
            } else {
                let variant = state_variant_name(state_name);
                if variant.is_empty()
                    || variant == "Default"
                    || !seen_state_variants.insert(variant)
                {
                    on_node.report(format!(
                        "state \u{201C}{state_name}\u{201D} collides with another state's enum variant name"
                    ));
                }
            }
        }

        let child_copies = copies.saturating_mul(preview_copies(node));
        for child in &node.children {
            pending.push((child, depth + 1, child_copies));
        }
        for variant in node.states.values() {
            pending.push((variant, depth + 1, copies));
        }
    }

    if preview_widgets > MAX_PREVIEW_WIDGETS {
        let source_noun = if comp_expanded.is_empty() {
            "repeaters"
        } else {
            "repeaters or components"
        };
        problems.push(Problem {
            place: container_place.to_string(),
            id: None,
            issue: format!(
                "its {source_noun} preview {preview_widgets} widgets on the canvas; a screen can preview {MAX_PREVIEW_WIDGETS}"
            ),
        });
    }
}

/// How many times the canvas draws each of `node`'s children: once, or once
/// per previewed copy when the node repeats them.
fn preview_copies(node: &WidgetNode) -> usize {
    node.repeater
        .as_ref()
        .map_or(1, |repeater| repeater.preview_len().max(1))
}

/// How many arrays and objects `value` opens, itself included.
fn json_depth(value: &serde_json::Value) -> usize {
    // Recursion is bounded: a value reaches a project only through
    // serde_json, which reads no deeper than `MAX_JSON_DEPTH`.
    match value {
        serde_json::Value::Array(items) => 1 + items.iter().map(json_depth).max().unwrap_or(0),
        serde_json::Value::Object(fields) => 1 + fields.values().map(json_depth).max().unwrap_or(0),
        _ => 0,
    }
}

/// Collects the problems found at one place.
struct Checker<'a> {
    place: &'a str,
    id: Option<&'a str>,
    problems: &'a mut Vec<Problem>,
}

impl Checker<'_> {
    fn report(&mut self, issue: impl Into<String>) {
        self.problems.push(Problem {
            place: self.place.to_string(),
            id: self.id.map(str::to_string),
            issue: issue.into(),
        });
    }

    fn number(&mut self, field: &str, value: f32, bounds: Bounds) {
        if !bounds.contains(value) {
            self.report(format!(
                "{field} is {value}; it must be from {} to {}",
                bounds.min, bounds.max
            ));
        }
    }

    fn optional(&mut self, field: &str, value: Option<f32>, bounds: Bounds) {
        if let Some(value) = value {
            self.number(field, value, bounds);
        }
    }

    fn optional_date(&mut self, field: &str, value: Option<&str>) -> Option<lumina_ui::CivilDate> {
        let raw = value?.trim();
        if raw.is_empty() {
            return None;
        }
        match lumina_ui::CivilDate::parse_flexible(raw) {
            Some(date) => Some(date),
            None => {
                self.report(format!(
                    "{field} is {raw:?}; expected a valid YYYY-MM-DD date"
                ));
                None
            }
        }
    }

    fn count(&mut self, field: &str, value: usize, bounds: Bounds) {
        if !bounds.holds_count(value) {
            self.report(format!(
                "{field} is {value}; it must be from {} to {}",
                bounds.min, bounds.max
            ));
        }
    }

    fn color(&mut self, field: &str, value: Option<&ColorValue>) {
        if let Some(color) = value
            && color.is_hex()
            && color.to_color().is_none()
        {
            self.report(format!(
                "{field} is \u{201C}{}\u{201D}, which is not a color; write #RRGGBB or #RRGGBBAA",
                color.0
            ));
        }
    }

    fn dimension(&mut self, field: &str, value: Option<Dimension>) {
        if let Some(Dimension::Px(v) | Dimension::Percent(v)) = value {
            self.number(field, v, NUMBER);
        }
    }

    fn edges(&mut self, field: &str, value: Option<&Edges>, bounds: Bounds) {
        match value {
            Some(Edges::Uniform(all)) => self.number(field, *all, bounds),
            Some(Edges::Individual {
                top,
                right,
                bottom,
                left,
            }) => {
                for (side, value) in [
                    ("top", top),
                    ("right", right),
                    ("bottom", bottom),
                    ("left", left),
                ] {
                    self.number(&format!("{field}.{side}"), *value, bounds);
                }
            }
            None => {}
        }
    }

    fn border_colors(&mut self, field: &str, value: Option<&BorderColors>) {
        match value {
            Some(BorderColors::Uniform(c)) => self.color(field, Some(c)),
            Some(BorderColors::Individual {
                top,
                right,
                bottom,
                left,
            }) => {
                for (side, color) in [
                    ("top", top),
                    ("right", right),
                    ("bottom", bottom),
                    ("left", left),
                ] {
                    self.color(&format!("{field}.{side}"), color.as_ref());
                }
            }
            None => {}
        }
    }

    fn presentation(&mut self, field: &str, pres: &ScreenPresentation) {
        match pres {
            ScreenPresentation::Replace | ScreenPresentation::Fullscreen => {}
            ScreenPresentation::Modal {
                max_width,
                max_height,
            } => {
                self.optional(&format!("{field}.max_width"), *max_width, SCREEN_SIZE);
                self.optional(&format!("{field}.max_height"), *max_height, SCREEN_SIZE);
            }
            ScreenPresentation::Sheet { detent, .. } => match detent {
                Some(SheetDetent::Fraction(f)) => {
                    self.number(&format!("{field}.detent"), *f, DETENT_FRACTION);
                }
                Some(SheetDetent::Height(h)) => {
                    self.number(&format!("{field}.detent"), *h, SCREEN_SIZE);
                }
                None => {}
            },
            ScreenPresentation::Drawer { size, .. } => {
                self.number(&format!("{field}.size"), *size, SCREEN_SIZE);
            }
            ScreenPresentation::Window {
                min_width,
                min_height,
                max_width,
                max_height,
                chrome,
                ..
            } => {
                self.optional(&format!("{field}.min_width"), *min_width, SCREEN_SIZE);
                self.optional(&format!("{field}.min_height"), *min_height, SCREEN_SIZE);
                self.optional(&format!("{field}.max_width"), *max_width, SCREEN_SIZE);
                self.optional(&format!("{field}.max_height"), *max_height, SCREEN_SIZE);
                if let Some([ix, iy]) = chrome.traffic_light_inset {
                    self.number(
                        &format!("{field}.chrome.traffic_light_inset.x"),
                        ix,
                        TRAFFIC_LIGHT_INSET,
                    );
                    self.number(
                        &format!("{field}.chrome.traffic_light_inset.y"),
                        iy,
                        TRAFFIC_LIGHT_INSET,
                    );
                }
                if let (Some(lo), Some(hi)) = (*min_width, *max_width)
                    && lo.is_finite()
                    && hi.is_finite()
                    && lo > hi
                {
                    self.report(format!(
                        "{field}.min_width ({lo}) exceeds {field}.max_width ({hi})"
                    ));
                }
                if let (Some(lo), Some(hi)) = (*min_height, *max_height)
                    && lo.is_finite()
                    && hi.is_finite()
                    && lo > hi
                {
                    self.report(format!(
                        "{field}.min_height ({lo}) exceeds {field}.max_height ({hi})"
                    ));
                }
            }
        }
    }

    fn depth(&mut self, node: &WidgetNode, depth: usize) {
        let mut levels_in_node = match &node.widget {
            Widget::Custom { properties, .. } => {
                let deepest = properties.values().map(json_depth).max().unwrap_or(0);
                JSON_LEVELS_IN_NODE.max(JSON_LEVELS_ABOVE_PROPERTY + deepest)
            }
            _ => JSON_LEVELS_IN_NODE,
        };
        if matches!(node.style.material, Some(MaterialRef::Inline(_))) {
            levels_in_node = levels_in_node.max(JSON_LEVELS_INLINE_MATERIAL);
        }
        if node.events.values().any(|a| {
            matches!(
                a,
                EventAction::PresentOverlay {
                    presentation: Some(_),
                    ..
                }
            )
        }) {
            levels_in_node = levels_in_node.max(4);
        }
        // The root's object is one level below the screen's, and each level
        // of the tree adds a `children` array and an object.
        let node_level = JSON_LEVELS_ABOVE_ROOT + 2 * depth - 1;
        if node_level + levels_in_node <= MAX_JSON_DEPTH {
            return;
        }
        if depth > MAX_TREE_DEPTH {
            self.report(format!(
                "it is nested {depth} levels deep; a project can nest {MAX_TREE_DEPTH}"
            ));
        } else {
            self.report(
                "its properties nest too deeply for a widget this far down the tree to be saved",
            );
        }
    }

    fn style(&mut self, style: &NodeStyle) {
        self.dimension("width", style.width);
        self.dimension("height", style.height);
        self.dimension("min_width", style.min_width);
        self.dimension("min_height", style.min_height);
        self.dimension("max_width", style.max_width);
        self.dimension("max_height", style.max_height);
        self.edges("padding", style.padding.as_ref(), NUMBER);
        self.edges("margin", style.margin.as_ref(), NUMBER);
        self.optional("flex_grow", style.flex_grow, NON_NEGATIVE);
        self.optional("flex_shrink", style.flex_shrink, NON_NEGATIVE);
        self.dimension("flex_basis", style.flex_basis);
        self.color("background", style.background.as_ref());
        self.optional("corner_radius", style.corner_radius, NON_NEGATIVE);
        self.edges("border_width", style.border_width.as_ref(), NON_NEGATIVE);
        self.border_colors("border_color", style.border_color.as_ref());
        self.optional("opacity", style.opacity, UNIT);
        if let Some(MaterialRef::Inline(def)) = &style.material {
            self.material_config("material", &def.config);
        }
        if let Some(mask) = &style.texture_mask {
            self.number("texture_mask.offset.x", mask.offset[0], NUMBER);
            self.number("texture_mask.offset.y", mask.offset[1], NUMBER);
            self.number(
                "texture_mask.blur_radius",
                mask.blur_radius,
                MASK_BLUR_RADIUS,
            );
        }
        self.optional("font_size", style.font_size, FONT_SIZE);
        if let Some(vars) = &style.font_variations {
            for (tag, &val) in vars {
                let bytes = tag.as_bytes();
                if bytes.len() != 4 || !bytes.iter().all(|b| b.is_ascii_graphic() || *b == b' ') {
                    self.report(format!(
                        "font_variations tag \"{tag}\" must be 4 ASCII characters"
                    ));
                }
                self.number(&format!("font_variations.{tag}"), val, NUMBER);
            }
        }
        self.color("text_color", style.text_color.as_ref());
        self.optional("perspective", style.perspective, PERSPECTIVE);
        if let Some([ox, oy]) = style.perspective_origin {
            self.number("perspective_origin.x", ox, UNIT);
            self.number("perspective_origin.y", oy, UNIT);
        }
        self.optional("rotation_x_deg", style.rotation_x_deg, ROTATION_DEG);
        self.optional("rotation_y_deg", style.rotation_y_deg, ROTATION_DEG);
        self.optional("rotation_z_deg", style.rotation_z_deg, ROTATION_DEG);
        self.optional("translate_z", style.translate_z, TRANSLATE_Z);
    }

    fn linear_color(&mut self, field: &str, color: Color) {
        self.number(&format!("{field}.r"), color.linear_r(), NUMBER);
        self.number(&format!("{field}.g"), color.linear_g(), NUMBER);
        self.number(&format!("{field}.b"), color.linear_b(), NUMBER);
        self.number(&format!("{field}.a"), color.alpha(), UNIT);
    }

    fn material_config(&mut self, prefix: &str, cfg: &MaterialConfig) {
        if let Some(bc) = &cfg.backdrop {
            self.number(
                &format!("{prefix}.blur_radius"),
                bc.blur_radius,
                NON_NEGATIVE,
            );
            self.number(
                &format!("{prefix}.capture_scale"),
                bc.capture_scale,
                Bounds::new(0.125, 1.0),
            );
            self.number(&format!("{prefix}.vibrancy"), bc.vibrancy, NON_NEGATIVE);
            self.number(&format!("{prefix}.brightness"), bc.brightness, BRIGHTNESS);
            self.number(
                &format!("{prefix}.effect_strength"),
                bc.effect_strength,
                UNIT,
            );
            self.number(
                &format!("{prefix}.noise_intensity"),
                bc.noise_intensity,
                UNIT,
            );
            self.number(
                &format!("{prefix}.displacement_strength"),
                bc.displacement_strength,
                NON_NEGATIVE,
            );
            self.number(
                &format!("{prefix}.displacement_edge_strength"),
                bc.displacement_edge_strength,
                NON_NEGATIVE,
            );
            self.number(
                &format!("{prefix}.displacement_edge_width"),
                bc.displacement_edge_width,
                NON_NEGATIVE,
            );
            self.number(
                &format!("{prefix}.displacement_edge_pull"),
                bc.displacement_edge_pull,
                NON_NEGATIVE,
            );
            self.number(
                &format!("{prefix}.displacement_ior"),
                bc.displacement_ior,
                DISPLACEMENT_IOR,
            );
            self.linear_color(&format!("{prefix}.glass_fill_color"), bc.glass_fill_color);
            self.linear_color(&format!("{prefix}.tint"), bc.tint);
            self.number(&format!("{prefix}.rim_width"), bc.rim_width, NON_NEGATIVE);
            self.linear_color(&format!("{prefix}.rim_fill_color"), bc.rim_fill_color);
            self.number(
                &format!("{prefix}.rim_brightness"),
                bc.rim_brightness,
                BRIGHTNESS,
            );
            if let Some(fallback) = bc.solid_fallback_color {
                self.linear_color(&format!("{prefix}.solid_fallback_color"), fallback);
            }
        }
        if let Some(grad) = &cfg.fill_gradient {
            self.linear_color(&format!("{prefix}.fill_gradient.start"), grad.start);
            self.linear_color(&format!("{prefix}.fill_gradient.end"), grad.end);
            self.number(
                &format!("{prefix}.fill_gradient.angle_degrees"),
                grad.angle_degrees,
                FILL_ANGLE,
            );
        }
        self.number(
            &format!("{prefix}.specular_intensity"),
            cfg.specular_intensity,
            NON_NEGATIVE,
        );
        self.number(
            &format!("{prefix}.specular_power"),
            cfg.specular_power,
            SPECULAR_POWER,
        );
        self.number(
            &format!("{prefix}.fresnel_intensity"),
            cfg.fresnel_intensity,
            NON_NEGATIVE,
        );
        self.number(
            &format!("{prefix}.light_position.x"),
            cfg.light_position[0],
            UNIT,
        );
        self.number(
            &format!("{prefix}.light_position.y"),
            cfg.light_position[1],
            UNIT,
        );
        self.number(
            &format!("{prefix}.lighting_strength"),
            cfg.lighting_strength,
            UNIT,
        );
        self.number(
            &format!("{prefix}.surface_effect_intensity"),
            cfg.surface_effect_intensity,
            UNIT,
        );
        self.number(
            &format!("{prefix}.surface_effect_chromatic"),
            cfg.surface_effect_chromatic,
            NON_NEGATIVE,
        );
        self.number(
            &format!("{prefix}.surface_effect_speed"),
            cfg.surface_effect_speed,
            NON_NEGATIVE,
        );
        self.number(
            &format!("{prefix}.bevel_intensity"),
            cfg.bevel_intensity,
            UNIT,
        );
        self.number(
            &format!("{prefix}.bevel_spread"),
            cfg.bevel_spread,
            NON_NEGATIVE,
        );
        self.linear_color(&format!("{prefix}.bevel_color"), cfg.bevel_color);
        self.number(
            &format!("{prefix}.corner_smoothing"),
            cfg.corner_smoothing,
            UNIT,
        );
        if let Some(border) = &cfg.border {
            for (i, w) in border.widths.iter().enumerate() {
                self.number(&format!("{prefix}.border.width[{i}]"), *w, NON_NEGATIVE);
            }
            for (i, c) in border.colors.iter().enumerate() {
                self.linear_color(&format!("{prefix}.border.color[{i}]"), *c);
            }
        }
        for (i, s) in cfg.shadows.iter().enumerate() {
            self.number(
                &format!("{prefix}.shadows[{i}].offset.x"),
                s.offset[0],
                NUMBER,
            );
            self.number(
                &format!("{prefix}.shadows[{i}].offset.y"),
                s.offset[1],
                NUMBER,
            );
            self.number(&format!("{prefix}.shadows[{i}].blur"), s.blur, NON_NEGATIVE);
            self.number(&format!("{prefix}.shadows[{i}].spread"), s.spread, NUMBER);
            self.linear_color(&format!("{prefix}.shadows[{i}].color"), s.color);
        }
    }

    fn repeater(&mut self, repeater: &RepeaterBinding) {
        self.count("sample_count", repeater.sample_count, PREVIEW_COUNT);
        if let Some(items) = &repeater.sample_data {
            self.count("sample_data.len", items.len(), PREVIEW_COUNT);
            let deepest = items.iter().map(json_depth).max().unwrap_or(0);
            if deepest > MAX_JSON_DEPTH {
                self.report(format!(
                    "sample_data nests {deepest} levels deep; the limit is {MAX_JSON_DEPTH}"
                ));
            }
        }
    }

    fn validation_rules(&mut self, rules: &[ValidationRule]) {
        for (i, rule) in rules.iter().enumerate() {
            if let ValidationType::Range { min, max } = &rule.rule {
                if !min.is_finite() {
                    self.report(format!(
                        "validation[{i}].min is {min}; it must be a finite number"
                    ));
                }
                if !max.is_finite() {
                    self.report(format!(
                        "validation[{i}].max is {max}; it must be a finite number"
                    ));
                }
                if min.is_finite() && max.is_finite() && min > max {
                    self.report(format!(
                        "validation[{i}] range min ({min}) exceeds max ({max})"
                    ));
                }
            }
        }
    }

    fn widget(&mut self, widget: &Widget) {
        match widget {
            Widget::VStack { gap } | Widget::HStack { gap } => self.optional("gap", *gap, NUMBER),
            Widget::Spacer { min_size } => self.optional("min_size", *min_size, NUMBER),
            Widget::RouteOutlet | Widget::ComponentSlot => {}
            Widget::ComponentInstance { overrides, .. } => {
                for (k, val) in overrides {
                    if let ComponentPropValue::F32(v) = val {
                        self.number(&format!("overrides.{k}"), *v, NUMBER);
                    }
                }
            }
            Widget::Divider {
                thickness, color, ..
            } => {
                self.optional("thickness", *thickness, NUMBER);
                self.color("color", color.as_ref());
            }
            Widget::SplitView { ratio, .. } => self.number("ratio", *ratio, UNIT),
            Widget::Panel { glass } => self.optional("glass", *glass, NUMBER),
            Widget::Slider {
                min,
                max,
                value,
                step,
            } => {
                self.number("min", *min, NUMBER);
                self.number("max", *max, NUMBER);
                self.number("value", *value, NUMBER);
                self.optional("step", *step, NUMBER);
                // Reported only for a pair of numbers; `min >= max` is false
                // for NaN, which the range checks above have already named.
                if min >= max {
                    self.report(format!(
                        "min is {min} and max is {max}; min must be below max"
                    ));
                }
            }
            Widget::TextArea { rows, .. } => {
                if let Some(rows) = rows {
                    self.count("rows", *rows, TEXT_AREA_ROWS);
                }
            }
            Widget::NumberInput {
                value,
                min,
                max,
                step,
                precision,
            } => {
                self.number("value", *value, NUMBER);
                self.optional("min", *min, NUMBER);
                self.optional("max", *max, NUMBER);
                self.optional("step", *step, NUMBER);
                if let Some(precision) = precision {
                    self.count("precision", *precision, PRECISION);
                }
            }
            Widget::Image {
                tint,
                corner_radius,
                ..
            } => {
                self.color("tint", tint.as_ref());
                self.optional("corner_radius", *corner_radius, NON_NEGATIVE);
            }
            Widget::Icon { size, color, .. } => {
                self.optional("size", *size, NUMBER);
                self.color("color", color.as_ref());
            }
            Widget::ProgressBar { value, .. } => self.number("value", *value, UNIT),
            Widget::Table {
                columns, row_count, ..
            } => {
                for column in columns {
                    self.number("a column's width", column.width, NUMBER);
                }
                self.count("row_count", *row_count, TABLE_ROWS);
            }
            Widget::Spinner { size, .. } => self.optional("size", *size, NUMBER),
            Widget::Skeleton { lines, .. } => self.count("lines", *lines, TABLE_ROWS),
            // An icon button draws its icon as a glyph of this size.
            Widget::IconButton { size, .. } => self.optional("size", *size, FONT_SIZE),
            Widget::DatePicker {
                value,
                min_date,
                max_date,
                ..
            } => {
                let parsed_min = self.optional_date("min_date", min_date.as_deref());
                let parsed_max = self.optional_date("max_date", max_date.as_deref());
                let _ = self.optional_date("value", value.as_deref());
                if let (Some(min), Some(max)) = (parsed_min, parsed_max)
                    && min > max
                {
                    self.report(format!(
                        "min_date is {} and max_date is {}; min_date must not be after max_date",
                        min.format_iso(),
                        max.format_iso()
                    ));
                }
            }
            Widget::Calendar {
                value,
                range_end,
                min_date,
                max_date,
                ..
            } => {
                let _ = self.optional_date("value", value.as_deref());
                let _ = self.optional_date("range_end", range_end.as_deref());
                let parsed_min = self.optional_date("min_date", min_date.as_deref());
                let parsed_max = self.optional_date("max_date", max_date.as_deref());
                if let (Some(min), Some(max)) = (parsed_min, parsed_max)
                    && min > max
                {
                    self.report(format!(
                        "min_date is {} and max_date is {}; min_date must not be after max_date",
                        min.format_iso(),
                        max.format_iso()
                    ));
                }
            }
            Widget::ZStack
            | Widget::ScrollView
            | Widget::Button { .. }
            | Widget::Checkbox { .. }
            | Widget::Toggle { .. }
            | Widget::RadioGroup { .. }
            | Widget::SegmentedControl { .. }
            | Widget::TextInput { .. }
            | Widget::ColorPicker
            | Widget::Select { .. }
            | Widget::Combobox { .. }
            | Widget::Label { .. }
            | Widget::Tabs { .. }
            | Widget::Badge { .. }
            | Widget::Chip { .. }
            | Widget::TreeView { .. }
            | Widget::ListView { .. }
            | Widget::Breadcrumb { .. }
            | Widget::MenuBar { .. }
            | Widget::Alert { .. }
            | Widget::EmptyState { .. }
            | Widget::ErrorState { .. }
            | Widget::RichLabel { .. }
            | Widget::Menu { .. }
            | Widget::Toolbar
            | Widget::StatusBar
            | Widget::Custom { .. } => {}
        }
    }
}

/// A widget's type, and its name when it has one: `Table “Orders”`.
fn describe(node: &WidgetNode) -> String {
    match &node.name {
        Some(name) => format!("{} \u{201C}{name}\u{201D}", node.widget.type_name()),
        None => node.widget.type_name().to_string(),
    }
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::description::TableColumnDef;

    /// A project whose one screen has `root` as its tree.
    fn project_of(root: WidgetNode) -> Project {
        let mut project = Project::new("Test");
        project.screens[0].root = root;
        project
    }

    /// A project holding one widget, read from its JSON the way a file's is.
    fn project_with_widget(widget_json: &str) -> Project {
        let widget: Widget = serde_json::from_str(widget_json).expect("the widget parses");
        project_of(WidgetNode::new(Widget::ZStack).with_child(WidgetNode::new(widget)))
    }

    fn project_with_style(style_json: &str) -> Project {
        let style: NodeStyle = serde_json::from_str(style_json).expect("the style parses");
        project_of(WidgetNode::new(Widget::Label { text: "x".into() }).with_style(style))
    }

    /// The one problem `project` has, as text.
    fn the_problem(project: &Project) -> String {
        let invalid = validate(project).expect_err("the project is invalid");
        assert_eq!(invalid.problems.len(), 1, "{invalid}");
        invalid.to_string()
    }

    /// A chain of `depth` widgets, each the only child of the one above.
    fn nested(depth: usize, leaf: Widget) -> WidgetNode {
        let mut node = WidgetNode::new(leaf);
        for _ in 1..depth {
            node = WidgetNode::new(Widget::VStack { gap: None }).with_child(node);
        }
        node
    }

    fn loads_back(project: &Project) -> bool {
        let json = serde_json::to_string(project).expect("the project serializes");
        serde_json::from_str::<Project>(&json).is_ok_and(|read| &read == project)
    }

    #[test]
    fn the_projects_the_builder_makes_are_valid() {
        assert_eq!(validate(&Project::new("Untitled")), Ok(()));
        let sample = crate::workspace::sample_project();
        assert_eq!(validate(&sample), Ok(()));
        assert!(loads_back(&sample));
        for name in crate::palette::widget_type_names() {
            let widget = Widget::default_for_type(name).expect("the palette's type exists");
            let project =
                project_of(WidgetNode::new(Widget::ZStack).with_child(WidgetNode::new(widget)));
            assert_eq!(validate(&project), Ok(()), "{name}");
        }
    }

    #[test]
    fn a_project_in_another_format_is_refused() {
        let mut project = Project::new("Test");
        project.version = SCHEMA_VERSION + 1;
        assert!(the_problem(&project).contains("newer Lumina Builder"));
        project.version = SCHEMA_VERSION - 1;
        assert!(the_problem(&project).contains("no longer read"));
    }

    #[test]
    fn a_screen_has_a_positive_finite_size() {
        for (width, height) in [(-480.0, 720.0), (480.0, 0.0), (f32::INFINITY, 720.0)] {
            let mut project = Project::new("Test");
            project.screens[0].width = width;
            project.screens[0].height = height;
            let problem = the_problem(&project);
            assert!(
                problem.starts_with("Screen \u{201C}Main\u{201D}: "),
                "{problem}"
            );
        }
        let mut project = Project::new("Test");
        project.screens[0].width = f32::NAN;
        assert!(the_problem(&project).contains("width is NaN"));
    }

    #[test]
    fn a_number_too_large_for_json_is_read_as_infinity_and_refused() {
        let project = project_with_widget(r#"{"type":"VStack","gap":1e39}"#);
        assert!(the_problem(&project).contains("gap is inf"));
    }

    #[test]
    fn a_table_holds_a_bounded_number_of_rows() {
        let project = project_with_widget(
            r#"{"type":"Table","columns":[],"row_count":18446744073709551615}"#,
        );
        let problem = the_problem(&project);
        assert!(
            problem.contains("row_count is 18446744073709551615; it must be from 0 to 10000"),
            "{problem}"
        );

        let at_the_limit = project_of(WidgetNode::new(Widget::Table {
            columns: vec![TableColumnDef::new("Name", 120.0)],
            row_count: MAX_TABLE_ROWS,
            striped: false,
        }));
        assert_eq!(validate(&at_the_limit), Ok(()));
    }

    #[test]
    fn a_number_input_shows_a_bounded_number_of_decimal_places() {
        let project = project_with_widget(r#"{"type":"NumberInput","precision":65536}"#);
        assert!(the_problem(&project).contains("precision is 65536"));
        let project = project_with_widget(r#"{"type":"NumberInput","precision":45}"#);
        assert_eq!(validate(&project), Ok(()));
    }

    #[test]
    fn a_sliders_minimum_is_below_its_maximum() {
        for json in [
            r#"{"type":"Slider","min":10,"max":0}"#,
            r#"{"type":"Slider","min":5,"max":5}"#,
        ] {
            let problem = the_problem(&project_with_widget(json));
            assert!(problem.contains("min must be below max"), "{problem}");
        }
    }

    #[test]
    fn a_font_size_is_at_least_a_pixel() {
        for size in ["0", "-14", "1e39"] {
            let problem = the_problem(&project_with_style(&format!(r#"{{"font_size":{size}}}"#)));
            assert!(problem.contains("font_size is"), "{problem}");
        }
        let problem = the_problem(&project_with_widget(
            r#"{"type":"IconButton","icon":"plus","label":"Add","size":0}"#,
        ));
        assert!(problem.contains("size is 0"), "{problem}");
    }

    #[test]
    fn a_colour_that_is_not_one_is_named() {
        let problem = the_problem(&project_with_style(r##"{"text_color":"#12345é0"}"##));
        assert!(
            problem.contains("text_color is \u{201C}#12345é0\u{201D}"),
            "{problem}"
        );
        // A name without `#` is a design token, resolved by the theme.
        assert_eq!(
            validate(&project_with_style(r#"{"background":"primary"}"#)),
            Ok(())
        );
    }

    #[test]
    fn style_numbers_keep_to_their_ranges() {
        for style in [
            r#"{"opacity":1.5}"#,
            r#"{"flex_grow":-1}"#,
            r#"{"corner_radius":-4}"#,
            r#"{"border_width":1e39}"#,
            r#"{"border_width":{"top":0,"right":0,"bottom":0,"left":-2}}"#,
            r#"{"border_width":{"top":1e39,"right":0,"bottom":0,"left":0}}"#,
            r##"{"border_color":{"left":"#nothex"}}"##,
            r#"{"width":{"px":1e39}}"#,
            r#"{"padding":{"top":0,"right":0,"bottom":1e39,"left":0}}"#,
            r#"{"margin":-1e39}"#,
        ] {
            assert!(validate(&project_with_style(style)).is_err(), "{style}");
        }
        // Valid uniform and per-edge borders pass validation.
        assert_eq!(
            validate(&project_with_style(
                r##"{"border_width":1,"border_color":"#D0D0D8"}"##
            )),
            Ok(())
        );
        assert_eq!(
            validate(&project_with_style(
                r##"{"border_width":{"top":1,"right":0,"bottom":0,"left":5},"border_color":{"top":"#334455","left":"#3B82F6"}}"##
            )),
            Ok(())
        );
        // Negative margins are how elements overlap.
        assert_eq!(validate(&project_with_style(r#"{"margin":-8}"#)), Ok(()));
    }

    #[test]
    fn every_widget_has_its_own_id() {
        let child = WidgetNode::new(Widget::Label { text: "a".into() });
        let twin = child.clone();
        let project = project_of(
            WidgetNode::new(Widget::VStack { gap: None })
                .with_child(child)
                .with_child(twin),
        );
        assert!(the_problem(&project).contains("shares its id"));

        let mut two_screens = Project::new("Test");
        let copy = two_screens.screens[0].clone();
        two_screens.screens.push(copy);
        assert!(the_problem(&two_screens).contains("shares its id"));
    }

    #[test]
    fn a_repeater_previews_a_bounded_number_of_copies() {
        let repeating = |count: usize, child: WidgetNode| {
            WidgetNode::new(Widget::VStack { gap: None })
                .with_repeater(RepeaterBinding {
                    sample_count: count,
                    ..RepeaterBinding::default()
                })
                .with_child(child)
        };
        let label = || WidgetNode::new(Widget::Label { text: "row".into() });

        let over = project_of(repeating(usize::MAX, label()));
        let invalid = validate(&over).expect_err("an unbounded preview is refused");
        assert!(
            invalid
                .to_string()
                .contains("sample_count is 18446744073709551615")
        );

        // One repeater within its own bound, the screen at its limit: the
        // repeater and 9,999 copies of the label.
        let at_the_limit = project_of(repeating(MAX_PREVIEW_WIDGETS - 1, label()));
        assert_eq!(validate(&at_the_limit), Ok(()));

        // Each repeater is modest; nested, they multiply past the screen's.
        let nested = project_of(repeating(100, repeating(100, repeating(100, label()))));
        let problem = the_problem(&nested);
        assert!(
            problem.contains("its repeaters preview 1010101 widgets on the canvas"),
            "{problem}"
        );
    }

    #[test]
    fn the_deepest_tree_a_project_holds_is_the_deepest_a_file_does() {
        assert_eq!(MAX_TREE_DEPTH, 61);

        // The widget that opens the most JSON below itself, at the limit.
        let deepest_leaf = || Widget::Table {
            columns: vec![TableColumnDef::new("Name", 120.0)],
            row_count: 3,
            striped: false,
        };
        let at_the_limit = project_of(nested(MAX_TREE_DEPTH, deepest_leaf()));
        assert_eq!(validate(&at_the_limit), Ok(()));
        assert!(loads_back(&at_the_limit));

        let one_deeper = project_of(nested(MAX_TREE_DEPTH + 1, deepest_leaf()));
        assert!(the_problem(&one_deeper).contains("nested 62 levels deep; a project can nest 61"));
        assert!(!loads_back(&one_deeper));
    }

    #[test]
    fn no_widget_opens_more_json_than_the_depth_rule_allows_for() {
        let mut style: NodeStyle = serde_json::from_str(
            r#"{"width":{"px":10},"padding":{"top":1,"right":1,"bottom":1,"left":1}}"#,
        )
        .unwrap();
        style.font_size = Some(12.0);
        for name in crate::palette::widget_type_names() {
            let widget = Widget::default_for_type(name).expect("the palette's type exists");
            let node = WidgetNode::new(widget)
                .with_style(style.clone())
                .with_repeater(RepeaterBinding::default())
                .with_navigation("on_click", "Main");
            let json = serde_json::to_value(&node).unwrap();
            // `json_depth` counts the node's own object.
            assert!(json_depth(&json) - 1 <= JSON_LEVELS_IN_NODE, "{name}");
        }
    }

    #[test]
    fn a_custom_widgets_properties_count_toward_the_depth() {
        let custom = |levels: usize| {
            let mut value = serde_json::json!(1);
            for _ in 0..levels {
                value = serde_json::json!([value]);
            }
            Widget::Custom {
                type_name: "Chart".into(),
                properties: [("data".to_string(), value)].into(),
            }
        };
        // At the deepest level a custom widget has room for one level of
        // properties, as much as any widget opens.
        let fits = project_of(nested(MAX_TREE_DEPTH, custom(1)));
        assert_eq!(validate(&fits), Ok(()));
        assert!(loads_back(&fits));

        let too_deep = project_of(nested(MAX_TREE_DEPTH, custom(2)));
        assert!(the_problem(&too_deep).contains("its properties nest too deeply"));
        assert!(!loads_back(&too_deep));

        // Higher up the tree there is room for them.
        let higher = project_of(nested(MAX_TREE_DEPTH - 1, custom(3)));
        assert_eq!(validate(&higher), Ok(()));
        assert!(loads_back(&higher));
    }

    #[test]
    fn every_problem_is_reported_and_a_long_list_is_counted() {
        let mut root = WidgetNode::new(Widget::VStack { gap: None });
        for _ in 0..PROBLEMS_LISTED + 3 {
            root = root.with_child(WidgetNode::new(Widget::ProgressBar {
                value: 2.0,
                label: None,
                indeterminate: false,
            }));
        }
        let invalid = validate(&project_of(root)).expect_err("the project is invalid");
        assert_eq!(invalid.problems.len(), PROBLEMS_LISTED + 3);
        let message = invalid.to_string();
        assert_eq!(message.lines().count(), PROBLEMS_LISTED + 1);
        assert!(message.ends_with("\u{2026}and 3 more."));
    }

    #[test]
    fn a_problem_names_the_screen_the_widget_and_its_id() {
        let table = WidgetNode::new(Widget::Table {
            columns: vec![],
            row_count: MAX_TABLE_ROWS + 1,
            striped: false,
        })
        .with_name("Orders");
        let id = table.id.0.clone();
        let problem = the_problem(&project_of(
            WidgetNode::new(Widget::ZStack).with_child(table),
        ));
        assert_eq!(
            problem,
            format!(
                "Screen \u{201C}Main\u{201D}, Table \u{201C}Orders\u{201D} (id {id}): \
                 row_count is 10001; it must be from 0 to 10000"
            )
        );
    }

    #[test]
    fn valid_named_and_inline_materials_pass_validation() {
        let mut project = Project::new("Materials");
        let frosted =
            crate::description::MaterialPreset::RefractiveLens.to_def(lumina::ColorScheme::Light);
        project
            .materials
            .insert("Sidebar Glass".to_string(), frosted.clone());
        project.screens[0].root.children.push(
            WidgetNode::new(Widget::Panel { glass: None }).with_style(NodeStyle {
                material: Some(MaterialRef::Named("Sidebar Glass".to_string())),
                ..Default::default()
            }),
        );
        project.screens[0].root.children.push(
            WidgetNode::new(Widget::Panel { glass: None }).with_style(NodeStyle {
                material: Some(MaterialRef::Inline(Box::new(frosted))),
                ..Default::default()
            }),
        );
        assert_eq!(validate(&project), Ok(()));
    }

    #[test]
    fn invalid_material_name_or_out_of_range_blur_is_rejected() {
        let mut project = Project::new("BadMaterial");
        let mut bad_def = crate::description::MaterialDef::default();
        bad_def.config.backdrop = Some(lumina::BackdropConfig::default().blur_radius(-4.0));
        project.materials.insert("   ".to_string(), bad_def);

        let err = validate(&project).expect_err("should reject empty name and negative blur");
        let msg = err.to_string();
        assert!(msg.contains("empty name"), "got: {msg}");
        assert!(msg.contains("blur_radius"), "got: {msg}");
    }

    #[test]
    fn inverted_or_non_finite_validation_range_is_rejected() {
        let mut project = Project::new("Validation");
        project.screens[0].root.children.push(
            WidgetNode::new(Widget::NumberInput {
                value: 5.0,
                min: None,
                max: None,
                step: None,
                precision: None,
            })
            .with_validation(vec![ValidationRule::new(
                ValidationType::Range {
                    min: 50.0,
                    max: 10.0,
                },
                "Bad range",
            )]),
        );
        let err = validate(&project).expect_err("inverted range should fail");
        assert!(err.to_string().contains("exceeds max"), "got: {err}");
    }

    #[test]
    fn negative_or_non_finite_toast_duration_is_rejected() {
        let mut project = Project::new("ToastCheck");
        let mut neg = crate::description::ToastReaction::new("Saved");
        neg.duration_secs = -1.5;
        project.toast_reactions.insert("Save".to_string(), neg);

        let err = validate(&project).expect_err("negative duration should fail");
        assert!(err.to_string().contains("duration_secs"), "got: {err}");
    }

    #[test]
    fn invalid_screen_presentation_bounds_are_rejected() {
        let mut project = Project::new("OverlayValidation");
        let mut modal = Screen::new("BadModal");
        modal.presentation = ScreenPresentation::Modal {
            max_width: Some(0.0),
            max_height: Some(-10.0),
        };
        let mut sheet = Screen::new("BadSheet");
        sheet.presentation = ScreenPresentation::Sheet {
            detent: Some(SheetDetent::Fraction(1.5)),
            grabber: true,
        };
        let mut drawer = Screen::new("BadDrawer");
        drawer.presentation = ScreenPresentation::Drawer {
            edge: crate::description::DrawerEdgeKind::Leading,
            size: -50.0,
        };
        project.screens.extend([modal, sheet, drawer]);

        let err = validate(&project).expect_err("out-of-range presentation bounds must fail");
        let msg = err.to_string();
        assert!(msg.contains("presentation.max_width"), "got: {msg}");
        assert!(msg.contains("presentation.max_height"), "got: {msg}");
        assert!(msg.contains("presentation.detent"), "got: {msg}");
        assert!(msg.contains("presentation.size"), "got: {msg}");
    }

    #[test]
    fn node_state_names_collisions_and_duplicate_ids_are_validated() {
        // Valid stateful node passes
        let mut ok_proj = Project::new("ValidStates");
        let card = WidgetNode::new(Widget::Panel { glass: None }).with_state(
            "loading",
            WidgetNode::new(Widget::Spinner {
                label: Some("Loading".into()),
                size: None,
            }),
        );
        ok_proj.screens[0].root.children.push(card);
        assert!(validate(&ok_proj).is_ok());

        // Invalid state name + colliding variant name fail
        let mut bad_names = Project::new("BadStateNames");
        let bad = WidgetNode::new(Widget::Panel { glass: None })
            .with_state(
                "123bad",
                WidgetNode::new(Widget::Label { text: "A".into() }),
            )
            .with_state(
                "default",
                WidgetNode::new(Widget::Label { text: "B".into() }),
            )
            .with_state(
                "loading",
                WidgetNode::new(Widget::Label { text: "C".into() }),
            )
            .with_state(
                "Loading",
                WidgetNode::new(Widget::Label { text: "D".into() }),
            );
        bad_names.screens[0].root.children.push(bad);
        let msg = validate(&bad_names).unwrap_err().to_string();
        assert!(msg.contains("123bad"), "got: {msg}");
        assert!(msg.contains("default"), "got: {msg}");
        assert!(msg.contains("collides"), "got: {msg}");

        // Duplicate NodeId between default node and state variant fails
        let mut dup_proj = Project::new("DupStateId");
        let base = WidgetNode::new(Widget::Label {
            text: "Base".into(),
        });
        let dup_variant = base.clone();
        let mut node = base;
        node.states.insert("loading".into(), dup_variant);
        dup_proj.screens[0].root.children.push(node);
        let dup_msg = validate(&dup_proj).unwrap_err().to_string();
        assert!(dup_msg.contains("shares its id"), "got: {dup_msg}");
    }

    #[test]
    fn displacement_ior_matches_lumina_clamp() {
        let mut proj = Project::new("IorBounds");
        let mut ok_def = crate::description::MaterialDef::default();
        let mut ok_backdrop = lumina::BackdropConfig::default();
        ok_backdrop.displacement_ior = 3.0;
        ok_def.config.backdrop = Some(ok_backdrop);
        proj.materials.insert("MaxIor".into(), ok_def);
        assert!(validate(&proj).is_ok());

        let mut bad_def = crate::description::MaterialDef::default();
        let mut bad_backdrop = lumina::BackdropConfig::default();
        bad_backdrop.displacement_ior = 3.5;
        bad_def.config.backdrop = Some(bad_backdrop);
        proj.materials.insert("TooHigh".into(), bad_def);
        let msg = validate(&proj).unwrap_err().to_string();
        assert!(msg.contains("displacement_ior"), "got: {msg}");
    }

    #[test]
    fn date_picker_and_calendar_date_validation() {
        let mut ok_proj = Project::new("DateValid");
        ok_proj.screens[0]
            .root
            .children
            .push(WidgetNode::new(Widget::DatePicker {
                value: Some("2026-06-15".into()),
                placeholder: "YYYY-MM-DD".into(),
                editable: true,
                clearable: true,
                show_today: true,
                monday_first: false,
                calendar_system: None,
                min_date: Some("2026-01-01".into()),
                max_date: Some("2026-12-31".into()),
            }));
        ok_proj.screens[0]
            .root
            .children
            .push(WidgetNode::new(Widget::Calendar {
                value: Some("2026-06-10".into()),
                range_mode: true,
                range_end: Some("2026-06-20".into()),
                show_today: true,
                show_clear: true,
                monday_first: true,
                calendar_system: None,
                min_date: Some("2026-06-01".into()),
                max_date: Some("2026-06-30".into()),
            }));
        assert!(validate(&ok_proj).is_ok());

        let mut bad_date = Project::new("BadDate");
        bad_date.screens[0]
            .root
            .children
            .push(WidgetNode::new(Widget::DatePicker {
                value: Some("2026-02-30".into()),
                placeholder: String::new(),
                editable: true,
                clearable: false,
                show_today: true,
                monday_first: false,
                calendar_system: None,
                min_date: None,
                max_date: None,
            }));
        let msg = validate(&bad_date).unwrap_err().to_string();
        assert!(
            msg.contains("expected a valid YYYY-MM-DD date"),
            "got: {msg}"
        );

        let mut inverted = Project::new("InvertedBounds");
        inverted.screens[0]
            .root
            .children
            .push(WidgetNode::new(Widget::Calendar {
                value: None,
                range_mode: false,
                range_end: None,
                show_today: false,
                show_clear: false,
                monday_first: false,
                calendar_system: None,
                min_date: Some("2026-12-31".into()),
                max_date: Some("2026-01-01".into()),
            }));
        let inv_msg = validate(&inverted).unwrap_err().to_string();
        assert!(
            inv_msg.contains("min_date must not be after max_date"),
            "got: {inv_msg}"
        );
    }

    #[test]
    fn responsive_breakpoints_artboards_and_overrides_validated() {
        let mut ok = Project::new("ResponsiveValid");
        ok.breakpoints = crate::description::ProjectBreakpoints {
            compact: 500.0,
            expanded: 960.0,
        };
        ok.min_window_size = Some([320.0, 480.0]);
        ok.artboards
            .push(crate::description::Artboard::new("Desktop", 880.0, 620.0));
        ok.artboards
            .push(crate::description::Artboard::new("Mobile", 390.0, 844.0));
        let mut stack = WidgetNode::new(Widget::HStack { gap: Some(12.0) });
        stack.edit_responsive_override(crate::description::ResponsiveSizeClass::Compact, |ov| {
            ov.direction = Some(crate::description::StackDirection::Vertical);
            ov.gap = Some(6.0);
        });
        ok.screens[0].root.children.push(stack);
        assert!(validate(&ok).is_ok());

        // compact >= expanded fails
        let mut bad_bp = Project::new("BadBp");
        bad_bp.breakpoints.compact = 1024.0;
        bad_bp.breakpoints.expanded = 1024.0;
        let msg = validate(&bad_bp).unwrap_err().to_string();
        assert!(msg.contains("breakpoints.compact"), "got: {msg}");

        // duplicate artboard id & empty name fail
        let mut bad_ab = Project::new("BadAb");
        let a = crate::description::Artboard::new("A", 800.0, 600.0);
        let mut b = a.clone();
        b.name = "  ".into();
        bad_ab.artboards = vec![a, b];
        let ab_msg = validate(&bad_ab).unwrap_err().to_string();
        assert!(ab_msg.contains("empty name"), "got: {ab_msg}");
        assert!(ab_msg.contains("shares its id"), "got: {ab_msg}");

        // invalid responsive override gap / style fails
        let mut bad_ov = Project::new("BadOv");
        let mut n = WidgetNode::new(Widget::VStack { gap: Some(8.0) });
        n.edit_responsive_override(crate::description::ResponsiveSizeClass::Compact, |ov| {
            ov.gap = Some(-4.0);
            ov.style.font_size = Some(0.0);
        });
        bad_ov.screens[0].root.children.push(n);
        let ov_msg = validate(&bad_ov).unwrap_err().to_string();
        assert!(ov_msg.contains("responsive.compact.gap"), "got: {ov_msg}");
        assert!(ov_msg.contains("font_size"), "got: {ov_msg}");
    }

    #[test]
    fn window_screen_validation_rejects_start_shell_and_inverted_bounds() {
        let mut proj = Project::new("WindowValidation");
        proj.screens[0].presentation = ScreenPresentation::window();
        let err = validate(&proj).expect_err("start screen cannot be a Window");
        assert!(
            err.to_string().contains("cannot be the start screen"),
            "got: {err}"
        );

        let mut proj2 = Project::new("WindowShellValidation");
        let mut shell_win = Screen::new_shell("ShellWin");
        shell_win.presentation = ScreenPresentation::window();
        let mut bad_bounds = Screen::new("BoundsWin");
        bad_bounds.presentation = ScreenPresentation::Window {
            title: Some("Inspector".into()),
            open_on_launch: false,
            allow_multiple: false,
            resizable: true,
            decorations: true,
            transparent: false,
            min_width: Some(800.0),
            min_height: Some(600.0),
            max_width: Some(400.0),
            max_height: Some(300.0),
            chrome: crate::description::WindowChrome::default(),
        };
        proj2.screens.extend([shell_win, bad_bounds]);
        let msg = validate(&proj2)
            .expect_err("shell window and inverted min/max bounds must fail")
            .to_string();
        assert!(
            msg.contains("cannot be the shared layout shell"),
            "got: {msg}"
        );
        assert!(msg.contains("min_width"), "got: {msg}");
        assert!(msg.contains("min_height"), "got: {msg}");
    }
}
