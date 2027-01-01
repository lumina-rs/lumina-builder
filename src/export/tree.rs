//! Widget-tree lowering — turning a screen's [`WidgetNode`]s into the
//! lumina-ui builder calls that rebuild it.
//!
//! The canvas renderer (`crate::canvas::render_widget`, `apply_node_style`,
//! `resolved_text`) is the reference: it already lowers every description type
//! to lumina-ui calls in Rust, so this module emits the *source form* of the
//! same calls and a designer's screen exports as what they saw. Two places
//! where a preview and a real app legitimately differ:
//!
//! - **State.** The canvas makes a throwaway `Signal` per render, which is
//!   right for a preview and wrong for an app — the control would reset on
//!   every rebuild and nothing could read it. Every stateful widget instead
//!   claims a field on the generated [`UiField`] set, which becomes `UiState`
//!   in `ui.rs` (design §9, decision 1).
//! - **Theme.** The canvas renders the designed app inside the Studio's own
//!   theme, so it passes `.theme(app_theme)` explicitly. An exported app *is*
//!   the designed app: its theme is ambient, and every builder picks it up
//!   without being told.
//!
//! Type-ramp tiers are emitted by name, never as the size they resolve to, so
//! that a re-themed app keeps the designer's intent (design §5).

use std::collections::{BTreeMap, HashMap, HashSet};
#[cfg(not(target_arch = "wasm32"))]
use std::path::Path;

use crate::assets::IconRegistry;
#[cfg(not(target_arch = "wasm32"))]
use crate::assets::{is_svg_bytes, is_svg_source};
use crate::description::{
    BackfaceVisibilityKind, BadgeVariant, ButtonVariant, ColorValue, ComponentDef, ComponentId,
    ComponentPropKind, ComponentPropValue, Dimension, Edges, EventAction, FontWeight, ImageFit,
    ImageLoopMode, MaterialDef, MaterialRef, NodeStyle, ResponsiveSizeClass, TableColumnDef,
    TextTier, TextureMaskMode, TextureMaskStyle, TooltipPlacement, TransformStyleKind,
    ValidationRule, ValidationTrigger, ValidationType, Widget, WidgetNode, parse_prop_binding,
};
use crate::materials::emit_material_expr;

use super::ExportError;
use super::codegen::{
    LoweredEvent, OverlayPlan, TransitionPlan, WindowPlan, escape_str, lower_event,
};
use super::expr::{BlockStmt, Expr};
use super::idents::{Deduper, field_ident};

/// One field of the generated `UiState`: the home for a stateful widget's
/// value, which must outlive the view rebuild that reads it.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct UiField {
    /// The field name, unique across the project.
    pub(super) name: String,
    /// The field's Rust type, as written in `ui.rs`.
    pub(super) ty: String,
    /// The expression `UiState::new` seeds it with.
    pub(super) init: String,
}

/// How a validated input reads its current string value from `state: &AppState`.
#[derive(Debug, Clone)]
pub(super) enum ValidatedInputKind {
    Text {
        field_path: String,
    },
    Number {
        field_path: String,
    },
    Date {
        field_path: String,
    },
    Select {
        field_path: String,
        options: Vec<String>,
    },
    Combobox {
        field_path: String,
    },
    MultiCombobox {
        field_path: String,
    },
}

/// Metadata collected while lowering one validated input widget so `codegen.rs`
/// can emit its rule list, change/blur helpers, and screen-level `validate_*()`.
#[derive(Debug, Clone)]
pub(super) struct ValidatedField {
    pub(super) screen_idx: usize,
    pub(super) field_key: String,
    pub(super) state_field: String,
    pub(super) trigger: ValidationTrigger,
    pub(super) kind: ValidatedInputKind,
    pub(super) on_change_event: Option<LoweredEvent>,
    pub(super) rules: Vec<Expr>,
}

/// A lowered reusable component function and optional companion state struct.
#[derive(Debug, Clone)]
pub(super) struct LoweredComponent {
    pub(super) id: ComponentId,
    pub(super) name: String,
    pub(super) description: String,
    pub(super) fn_name: String,
    pub(super) state_struct: String,
    pub(super) state_fields: Vec<UiField>,
    pub(super) uses_cx: bool,
    pub(super) uses_state: bool,
    pub(super) needs_theme: bool,
    /// `(prop_name, param_ident, rust_ty, used)` in declaration order.
    pub(super) props: Vec<(String, String, String, bool)>,
    /// `(event_name, param_ident, needs_rc, used)` in declaration order.
    pub(super) events: Vec<(String, String, bool, bool)>,
    /// `Some(slot_param_ident)` when the component contains a `ComponentSlot`.
    pub(super) slot_param: Option<String>,
    pub(super) view: Expr,
}

/// A screen's lowered body, plus what the enclosing function must provide.
#[derive(Debug, Clone)]
pub(super) struct LoweredTree {
    /// The expression the `{name}_view` function returns.
    pub(super) view: Expr,
    /// Whether the body reads `cx: &AppContext` (e.g. opening/closing secondary windows).
    pub(super) uses_cx: bool,
    /// Whether the body reads `state` — for events or for `UiState` fields.
    pub(super) uses_state: bool,
    /// Whether the body needs `let theme = ThemeContext::current_theme();`,
    /// which a control resolving a type-ramp tier does.
    pub(super) needs_theme: bool,
    /// Whether this shell screen's body consumed its `outlet: View` parameter (§1.1).
    pub(super) uses_outlet: bool,
}

/// The named steps of the spacing scale, largest last, with the source they
/// are written as.
const SPACE_STEPS: [(lumina_ui::theme::Space, &str); 6] = [
    (lumina_ui::theme::Space::Xs, "Space::Xs"),
    (lumina_ui::theme::Space::Sm, "Space::Sm"),
    (lumina_ui::theme::Space::Md, "Space::Md"),
    (lumina_ui::theme::Space::Lg, "Space::Lg"),
    (lumina_ui::theme::Space::Xl, "Space::Xl"),
    (lumina_ui::theme::Space::Xxl, "Space::Xxl"),
];

/// The named radius steps, in the order a measure is matched against them.
const RADIUS_STEPS: [(lumina_ui::Radius, &str); 6] = [
    (lumina_ui::Radius::None, "Radius::None"),
    (lumina_ui::Radius::Sm, "Radius::Sm"),
    (lumina_ui::Radius::Md, "Radius::Md"),
    (lumina_ui::Radius::Lg, "Radius::Lg"),
    (lumina_ui::Radius::Xl, "Radius::Xl"),
    (lumina_ui::Radius::Full, "Radius::Full"),
];

/// The default border color `apply_node_style` falls back to when a node sets
/// a border width but no color.
const DEFAULT_BORDER_COLOR: &str = "Color::hex(0x888888)";

/// One deduplicated asset (image or SVG icon) embedded into `ui.rs` via
/// `include_bytes!("../<rel_path>")` and copied into the exported crate's
/// `assets/` directory (§2.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ExportAssetEntry {
    /// Rust constant identifier in `ui.rs` (e.g. `ASSET_IMG_HERO`, `ASSET_ICON_SAVE`).
    pub(super) const_name: String,
    /// Relative path from the exported crate root (e.g. `"assets/hero.png"`).
    pub(super) rel_path: String,
    /// Raw file contents written to `<export_dir>/<rel_path>`.
    pub(super) bytes: Vec<u8>,
}

/// Lowers widget trees for one project, accumulating the `UiState` fields the
/// stateful widgets claim along the way.
pub(super) struct Lowerer<'a> {
    idents: &'a super::idents::IdentMap,
    /// The project's theme, which resolves a designed gap back to the named
    /// spacing step that produced it.
    theme: std::rc::Rc<dyn lumina_ui::theme::Theme>,
    scheme: lumina::ColorScheme,
    is_adaptive: bool,
    transitions: &'a TransitionPlan,
    materials: &'a std::collections::BTreeMap<String, MaterialDef>,
    keyboard_shortcuts: &'a [crate::description::KeyboardShortcut],
    custom_widgets: &'a crate::custom_widgets::CustomWidgetRegistry,
    fields: Vec<UiField>,
    field_names: Deduper,
    validation_field: Option<String>,
    validated_fields: Vec<ValidatedField>,
    /// Resolved `UiState` field name for each stateful node (`node_id -> field_name`) (§1.16).
    node_state_fields: std::collections::HashMap<String, String>,
    placeholders: bool,
    /// Optional project directory for reading project-relative image files & user icon folders.
    #[cfg(not(target_arch = "wasm32"))]
    project_dir: Option<&'a Path>,
    /// Bundled + user icon sets for resolving icon names during export.
    icon_registry: IconRegistry,
    /// Deduplicated embedded assets in deterministic encounter order.
    assets: Vec<ExportAssetEntry>,
    /// `source_path -> (const_name, is_svg)` for image deduplication.
    image_consts: BTreeMap<String, (String, bool)>,
    /// `canonical_icon_id -> const_name` for icon deduplication.
    icon_consts: BTreeMap<String, String>,
    /// Deduper for `ASSET_*` constant names.
    asset_const_names: Deduper,
    /// Deduper for destination relative paths under `assets/`.
    asset_rel_paths: Deduper,
    /// True if any lowered image uses a tint color (emits `fn tint_matrix`).
    needs_tint_helper: bool,
    /// Resolved design tokens for the project's active theme + custom tokens (§3.1).
    tokens: crate::tokens::ResolvedTokens,
    /// Referenced custom design-token constants (`const_name -> (rust_type, rust_expr)`).
    token_consts: BTreeMap<String, (String, String)>,
    /// Deduplicated adaptive preset material helpers `(preset, fn_name, body_expr)`.
    preset_materials: Vec<(crate::materials::MaterialPreset, String, String)>,
    /// Deduper seeded with user material function names so preset helpers never collide.
    preset_material_names: Deduper,
    /// Project component definitions keyed by stable `ComponentId`.
    components_by_id: HashMap<ComponentId, &'a ComponentDef>,
    /// Components lowered so far in topological order (leaves first).
    lowered_components: Vec<LoweredComponent>,
    /// Lookup from `ComponentId` to index in `lowered_components`.
    lowered_component_by_id: HashMap<ComponentId, usize>,
    /// When `true`, emit logical inline edge setters (`padding_inline_start`/`end`,
    /// `margin_inline_start`/`end`, `border_inline_start`/`end`) for RTL readiness.
    logical_edges: bool,
    /// Secondary desktop window plan populated before lowering screens.
    windows: WindowPlan,
}

impl<'a> Lowerer<'a> {
    pub(super) fn new(
        project: &'a crate::description::Project,
        idents: &'a super::idents::IdentMap,
        transitions: &'a TransitionPlan,
        custom_widgets: &'a crate::custom_widgets::CustomWidgetRegistry,
        #[cfg(not(target_arch = "wasm32"))] project_dir: Option<&'a Path>,
    ) -> Self {
        #[cfg_attr(target_arch = "wasm32", allow(unused_mut))]
        let mut icon_registry = IconRegistry::new();
        #[cfg(not(target_arch = "wasm32"))]
        icon_registry.sync_user_dirs(&project.icon_dirs, project_dir);
        let mut preset_material_names = Deduper::new();
        for m in idents.materials() {
            preset_material_names.unique(&m.fn_name);
        }
        Self {
            idents,
            theme: crate::canvas::resolve_project_theme(project),
            scheme: project.active_color_scheme(),
            is_adaptive: project.is_adaptive(),
            transitions,
            materials: &project.materials,
            keyboard_shortcuts: &project.keyboard_shortcuts,
            custom_widgets,
            fields: Vec::new(),
            field_names: Deduper::new(),
            validation_field: None,
            validated_fields: Vec::new(),
            node_state_fields: std::collections::HashMap::new(),
            placeholders: false,
            #[cfg(not(target_arch = "wasm32"))]
            project_dir,
            icon_registry,
            assets: Vec::new(),
            image_consts: BTreeMap::new(),
            icon_consts: BTreeMap::new(),
            asset_const_names: Deduper::new(),
            asset_rel_paths: Deduper::new(),
            needs_tint_helper: false,
            tokens: crate::tokens::ResolvedTokens::from_project(
                project,
                crate::theme_editor::ThemePole::Light,
            ),
            token_consts: BTreeMap::new(),
            preset_materials: Vec::new(),
            preset_material_names,
            components_by_id: project
                .components
                .iter()
                .map(|c| (c.id.clone(), c))
                .collect(),
            lowered_components: Vec::new(),
            lowered_component_by_id: HashMap::new(),
            logical_edges: project.export.logical_edges,
            windows: WindowPlan::default(),
        }
    }

    pub(super) fn set_windows(&mut self, windows: WindowPlan) {
        self.windows = windows;
    }

    pub(super) fn into_windows(self) -> Vec<super::codegen::ResolvedWindow> {
        self.windows.windows
    }

    /// Reusable components lowered so far, in topological order.
    pub(super) fn lowered_components(&self) -> &[LoweredComponent] {
        &self.lowered_components
    }

    /// Custom design-token constants referenced during lowering (`const_name -> (ty, expr)`).
    pub(super) fn token_consts(&self) -> &BTreeMap<String, (String, String)> {
        &self.token_consts
    }

    /// Adaptive preset material helpers collected during lowering (`(fn_name, body_expr)`).
    pub(super) fn preset_materials(&self) -> impl Iterator<Item = (&str, &str)> {
        self.preset_materials
            .iter()
            .map(|(_, name, expr)| (name.as_str(), expr.as_str()))
    }

    /// Registers a custom `f32` token constant and returns its Rust identifier.
    fn claim_f32_token_const(&mut self, prefix: &str, name: &str, value: f32) -> String {
        let ident = crate::tokens::token_const_ident(prefix, name);
        self.token_consts
            .entry(ident.clone())
            .or_insert_with(|| ("f32".to_string(), float(value)));
        ident
    }

    /// Registers a `$palette` color token constant and returns its Rust identifier.
    fn claim_color_token_const(&mut self, name: &str, color: lumina::Color) -> String {
        let ident = crate::tokens::token_const_ident("TOKEN_COLOR_", name);
        let expr = color_literal_expr(color);
        self.token_consts
            .entry(ident.clone())
            .or_insert_with(|| ("Color".to_string(), expr));
        ident
    }

    /// Lowers a [`ColorValue`] to a Rust expression: literal `Color::hex(...)`,
    /// live `theme.colors().<role>` (setting `ctx.needs_theme = true`), or a
    /// `TOKEN_COLOR_*` constant for `$palette` tokens.
    fn color_source(
        &mut self,
        value: Option<&ColorValue>,
        ctx: &mut NodeContext,
    ) -> Option<String> {
        let cv = value?;
        if cv.is_hex() {
            return hex_color_source(Some(cv));
        }
        let raw = cv.0.trim();
        if raw.is_empty() {
            return None;
        }
        let role_candidate = raw.strip_prefix('$').unwrap_or(raw);
        if !raw.starts_with('$')
            && let Some(role) = crate::tokens::color_role_from_token_name(role_candidate)
        {
            ctx.needs_theme = true;
            return Some(format!(
                "theme.colors().{}",
                crate::tokens::color_role_rust_field(role)
            ));
        }
        if let Some(col) = self.tokens.resolve_color(cv) {
            if let Some(role) = crate::tokens::color_role_from_token_name(role_candidate)
                && !self.tokens.colors.contains_key(raw)
            {
                ctx.needs_theme = true;
                return Some(format!(
                    "theme.colors().{}",
                    crate::tokens::color_role_rust_field(role)
                ));
            }
            return Some(self.claim_color_token_const(raw, col));
        }
        None
    }

    fn color_expr(&mut self, value: Option<&ColorValue>, ctx: &mut NodeContext) -> Option<Expr> {
        self.color_source(value, ctx).map(Expr::atom)
    }

    /// Resolves a spacing token name to a `Space::*` expression (theme step or custom const).
    fn space_token_expr(&mut self, name: &str) -> Option<String> {
        if let Some(slot) = crate::tokens::SpacingTokenSlot::parse(name) {
            return Some(slot.space_expr().to_string());
        }
        let px = self.tokens.resolve_spacing(name)?;
        let ident = self.claim_f32_token_const("TOKEN_SPACE_", name, px);
        Some(format!("Space::Px({ident})"))
    }

    /// Resolves a radius token name to a `Radius::*` expression (theme step or custom const).
    fn radius_token_expr(&mut self, name: &str) -> Option<String> {
        if let Some(slot) = crate::tokens::RadiusTokenSlot::parse(name) {
            return Some(slot.radius_expr().to_string());
        }
        let px = self.tokens.resolve_radius(name)?;
        let ident = self.claim_f32_token_const("TOKEN_RADIUS_", name, px);
        Some(format!("Radius::Px({ident})"))
    }

    /// Deduplicated image & icon assets collected across lowered screens.
    pub(super) fn assets(&self) -> &[ExportAssetEntry] {
        &self.assets
    }

    /// Whether any lowered image used a tint color requiring `fn tint_matrix`.
    pub(super) fn needs_tint_helper(&self) -> bool {
        self.needs_tint_helper
    }

    /// Returns the `Screen` enum variant name for `node` when it opted into
    /// active-route highlighting and targets a valid routed screen (§1.1).
    fn active_route_variant(&self, node: &WidgetNode) -> Option<&str> {
        let target = node.active_route_target()?;
        self.idents.route_variant(target)
    }

    /// Returns a `Shortcut::…` expression for `node` when it opted into
    /// displaying an inline shortcut hint and has a bound project shortcut (§1.19).
    fn inline_shortcut_expr(&self, node: &WidgetNode) -> Option<String> {
        if !node.show_shortcut_hint {
            return None;
        }
        node.events.values().find_map(|action| {
            let crate::description::EventAction::Handler { name, .. } = action else {
                return None;
            };
            let sc = self.keyboard_shortcuts.iter().find(|s| s.event == *name)?;
            super::codegen::shortcut_rust_expr(sc)
        })
    }

    /// Claims (or reuses) an embedded icon asset constant for `icon_name`,
    /// returning an `IconSource::Svg(ASSET_ICON_...)` expression if resolved
    /// in any registered icon set, or `IconSource::glyph(...)` otherwise.
    fn lower_icon_source(&mut self, icon_name: &str) -> Expr {
        let Some(resolved) = self.icon_registry.resolve(icon_name) else {
            return Expr::call("IconSource::glyph", vec![Expr::atom(glyph(icon_name))]);
        };
        let key = resolved.canonical_id();
        let const_name = if let Some(existing) = self.icon_consts.get(&key) {
            existing.clone()
        } else {
            let base = format!("ASSET_ICON_{}", sanitize_const_stem(&key));
            let name = self.asset_const_names.unique(&base);
            let rel_path = format!("assets/icons/{key}.svg");
            self.assets.push(ExportAssetEntry {
                const_name: name.clone(),
                rel_path,
                bytes: resolved.svg_bytes().to_vec(),
            });
            self.icon_consts.insert(key, name.clone());
            name
        };
        Expr::call("IconSource::Svg", vec![Expr::atom(const_name)])
    }

    /// Claims (or reuses) an embedded image asset constant for `source`,
    /// returning `Some((const_name, is_svg))` when the image bytes can be read
    /// from disk relative to `project_dir`.
    fn claim_image_asset(&mut self, source: &str) -> Option<(String, bool)> {
        let trimmed = source.trim();
        if trimmed.is_empty() {
            return None;
        }
        if let Some(existing) = self.image_consts.get(trimmed) {
            return Some(existing.clone());
        }

        #[cfg(target_arch = "wasm32")]
        {
            let _ = trimmed;
            None
        }

        #[cfg(not(target_arch = "wasm32"))]
        {
            let resolved = crate::assets::resolve_asset_path(trimmed, self.project_dir)?;
            let bytes = std::fs::read(&resolved).ok()?;

            let is_svg = is_svg_source(trimmed) || is_svg_bytes(&bytes);
            let file_name = trimmed
                .rsplit(['/', '\\'])
                .next()
                .filter(|s| !s.is_empty())
                .unwrap_or("image");
            let stem = file_name
                .rsplit_once('.')
                .map(|(s, _)| s)
                .unwrap_or(file_name);
            let ext = file_name.rsplit_once('.').map(|(_, e)| e);

            let base_const = format!("ASSET_IMG_{}", sanitize_const_stem(stem));
            let const_name = self.asset_const_names.unique(&base_const);

            let clean_rel = normalized_asset_rel_path(trimmed, file_name);
            let unique_rel = claim_unique_asset_path(&mut self.asset_rel_paths, &clean_rel, ext);

            self.assets.push(ExportAssetEntry {
                const_name: const_name.clone(),
                rel_path: unique_rel,
                bytes,
            });
            self.image_consts
                .insert(trimmed.to_string(), (const_name.clone(), is_svg));
            Some((const_name, is_svg))
        }
    }

    /// Lowers a [`MaterialRef`] to its Rust expression (`fn_name()`, preset
    /// constructor, or inline `Material::new()...`).
    fn material_expr(&mut self, mat_ref: &MaterialRef) -> Option<String> {
        match mat_ref {
            MaterialRef::Named(name) => self.idents.material_fn(name).map(|f| format!("{f}()")),
            MaterialRef::Preset(preset) => {
                if self.is_adaptive {
                    match preset {
                        crate::materials::MaterialPreset::GlassRegular => {
                            return Some(
                                "Material::glass(GlassVariant::Regular, preferences().color_scheme)"
                                    .to_string(),
                            );
                        }
                        crate::materials::MaterialPreset::GlassClear => {
                            return Some(
                                "Material::glass(GlassVariant::Clear, preferences().color_scheme)"
                                    .to_string(),
                            );
                        }
                        other if other.is_scheme_adaptive() => {
                            if let Some((_, fn_name, _)) =
                                self.preset_materials.iter().find(|(p, _, _)| p == other)
                            {
                                return Some(format!("{fn_name}()"));
                            }
                            let fn_name = self.preset_material_names.unique(other.helper_fn_name());
                            let body = other.adaptive_rust_body();
                            self.preset_materials.push((*other, fn_name.clone(), body));
                            return Some(format!("{fn_name}()"));
                        }
                        _ => {}
                    }
                }
                Some(preset.rust_expr(self.scheme))
            }
            MaterialRef::Inline(def) => Some(emit_material_expr(&def.config)),
        }
    }

    fn material_has_backdrop(&self, mat_ref: &MaterialRef) -> bool {
        mat_ref
            .resolve_config(self.materials, self.scheme)
            .is_some_and(|c| c.backdrop.is_some())
    }

    /// The `UiState` fields claimed so far, in the order they were claimed.
    pub(super) fn fields(&self) -> &[UiField] {
        &self.fields
    }

    /// The validated input fields recorded across screens, in encounter order.
    pub(super) fn validated_fields(&self) -> &[ValidatedField] {
        &self.validated_fields
    }

    /// Whether any node lowered to a stand-in rather than the widget itself,
    /// which the generated header warns the reader about.
    pub(super) fn has_placeholders(&self) -> bool {
        self.placeholders
    }

    /// Resolved `UiState` field name per stateful node ID (§1.16).
    pub(super) fn node_state_fields(&self) -> &std::collections::HashMap<String, String> {
        &self.node_state_fields
    }

    /// Ensures `UiState` owns a `ValidationState` field and returns its name.
    fn ensure_validation_field(&mut self, ctx: &mut NodeContext) -> String {
        ctx.uses_state = true;
        if let Some(ref name) = self.validation_field {
            return name.clone();
        }
        let name = self.field_names.unique("validation");
        self.fields.push(UiField {
            name: name.clone(),
            ty: "ValidationState".to_string(),
            init: "ValidationState::new()".to_string(),
        });
        self.validation_field = Some(name.clone());
        name
    }

    /// Claims a `UiState` field for a project-level reaction (guard visibility
    /// signal or `ToastHost`), sharing the same deduper as stateful widgets so
    /// field names can never collide.
    pub(super) fn claim_reaction_field(&mut self, base: &str, ty: &str, init: &str) -> String {
        let name = self.field_names.unique(base);
        self.fields.push(UiField {
            name: name.clone(),
            ty: ty.to_string(),
            init: init.to_string(),
        });
        name
    }

    /// Lowers one reusable [`ComponentDef`] to a standalone function and optional
    /// companion state struct. Must be called in topological order (leaves first)
    /// so nested `ComponentInstance` nodes can read their callee's signature.
    pub(super) fn component(
        &mut self,
        def: &'a ComponentDef,
        overlays: &OverlayPlan,
    ) -> Result<(), ExportError> {
        let Some(ident) = self.idents.component(&def.id).cloned() else {
            return Ok(());
        };
        let mut param_dedup = Deduper::new();
        // Reserve names that may appear as parameters, local bindings, or imported
        // lumina_ui widget constructor functions in the component body.
        const RESERVED_PARAM_NAMES: &[&str] = &[
            "state",
            "comp_state",
            "theme",
            "child_views",
            "view",
            "ts",
            "nav",
            "vis",
            "pres",
            "sig",
            "shadow",
            "panes",
            "first",
            "second",
            // Widget / layout builder functions from lumina_ui::prelude::*
            "vstack",
            "hstack",
            "zstack",
            "spacer",
            "divider",
            "scroll_view",
            "split_view",
            "panel",
            "button",
            "checkbox",
            "toggle",
            "radio_group",
            "slider",
            "text_input",
            "text_area",
            "number_input",
            "select",
            "label",
            "image_bytes",
            "icon",
            "tabs",
            "progress_bar",
            "badge",
            "chip",
            "table",
            "tree_view",
            "list_view",
            "breadcrumb",
            "menu_bar",
            "menu_bar_item",
            "spinner",
            "rich_label",
            "icon_button",
            "menu",
            "menu_item",
            "toolbar",
            "status_bar",
            "color_picker",
            "component",
            "date_picker",
            "calendar",
            "file_picker",
            "confirm_dialog",
            "alert_dialog",
            "preferences",
            "width_class",
            "with_control_size",
            "toggle_color_scheme",
            "tint_filter",
        ];
        for reserved in RESERVED_PARAM_NAMES {
            param_dedup.unique(reserved);
        }
        // Also reserve other generated component/screen/material/wrapper fn names
        // so a prop named after a nested component never shadows its function call.
        for c in self.idents.components() {
            param_dedup.unique(&c.fn_name);
        }

        let mut prop_params = HashMap::new();
        let mut ordered_props = Vec::with_capacity(def.props.len());
        for prop in &def.props {
            let raw_base = field_ident(&prop.name);
            let base = if RESERVED_PARAM_NAMES.contains(&raw_base.as_str()) {
                format!("{raw_base}_prop")
            } else {
                raw_base
            };
            let param_ident = param_dedup.unique(&base);
            prop_params.insert(prop.name.clone(), param_ident.clone());
            ordered_props.push((
                prop.name.clone(),
                param_ident,
                prop_rust_ty(&prop.kind).to_string(),
            ));
        }

        let event_usage = scan_component_event_usage(&def.root, false);
        let mut event_params = HashMap::new();
        let mut ordered_events = Vec::with_capacity(def.events.len());
        for ev in &def.events {
            let base = field_ident(&ev.name);
            let param_ident = param_dedup.unique(&base);
            let needs_rc = event_usage.get(&ev.name).is_some_and(|u| u.needs_rc());
            event_params.insert(ev.name.clone(), (param_ident.clone(), needs_rc));
            ordered_events.push((ev.name.clone(), param_ident, needs_rc));
        }

        let has_slot = crate::description::component_contains_slot(&def.root);
        let slot_param = param_dedup.unique("children");

        let mut ctx = NodeContext {
            screen_idx: 0,
            screen: &def.name,
            screen_slug: ident.fn_name.clone(),
            needs_theme: false,
            uses_cx: false,
            uses_state: false,
            state_is_owned: false,
            is_shell: false,
            in_shell_chrome: false,
            uses_outlet: false,
            is_elevated_overlay_root: false,
            in_repeater: false,
            repeater_stack: Vec::new(),
            component_keys: Deduper::new(),
            disambiguate_scroll_keys: has_conditional_sibling_scroll_views(&def.root),
            component: Some(ComponentScope {
                def,
                prop_params,
                event_params,
                slot_param: slot_param.clone(),
                used_props: HashSet::new(),
                used_events: HashSet::new(),
                used_slot: false,
                comp_fields: Vec::new(),
                comp_field_names: Deduper::new(),
            }),
        };

        let view = if def.root.is_hidden_everywhere() {
            Expr::call0("View::new")
        } else {
            let body = self.node(&def.root, overlays, &mut ctx)?;
            if let Some(cond) = combined_visibility_cond(&def.root, &mut ctx) {
                Expr::IfElse {
                    cond,
                    then_branch: Box::new(body),
                    else_branch: Box::new(Expr::call0("View::new")),
                }
            } else {
                body
            }
        };

        let Some(scope) = ctx.component else {
            return Ok(());
        };

        let props = ordered_props
            .into_iter()
            .map(|(name, param_ident, ty)| {
                let used = scope.used_props.contains(&name);
                (name, param_ident, ty, used)
            })
            .collect();
        let events = ordered_events
            .into_iter()
            .map(|(name, param_ident, needs_rc)| {
                let used = scope.used_events.contains(&name);
                (name, param_ident, needs_rc && used, used)
            })
            .collect();
        let final_slot = (has_slot || scope.used_slot).then_some(slot_param);

        let idx = self.lowered_components.len();
        self.lowered_component_by_id.insert(def.id.clone(), idx);
        self.lowered_components.push(LoweredComponent {
            id: def.id.clone(),
            name: def.name.clone(),
            description: def.description.clone(),
            fn_name: ident.fn_name,
            state_struct: ident.state_struct,
            state_fields: scope.comp_fields,
            uses_cx: ctx.uses_cx,
            uses_state: ctx.uses_state,
            needs_theme: ctx.needs_theme,
            props,
            events,
            slot_param: final_slot,
            view,
        });
        Ok(())
    }

    /// Lowers one screen's root node to the body of its view function.
    pub(super) fn screen(
        &mut self,
        screen_idx: usize,
        screen: &crate::description::Screen,
        overlays: &OverlayPlan,
    ) -> Result<LoweredTree, ExportError> {
        let before = self.fields.len();
        let screen_slug = self
            .idents
            .screens()
            .get(screen_idx)
            .map(|s| {
                s.view_fn
                    .strip_suffix("_view")
                    .unwrap_or(&s.view_fn)
                    .to_string()
            })
            .unwrap_or_else(|| field_ident(&screen.name));
        let mut ctx = NodeContext {
            screen_idx,
            screen: &screen.name,
            screen_slug,
            needs_theme: false,
            uses_cx: false,
            uses_state: false,
            state_is_owned: false,
            is_shell: screen.is_shell,
            in_shell_chrome: false,
            uses_outlet: false,
            is_elevated_overlay_root: screen.presentation.uses_elevated_panel(),
            in_repeater: false,
            repeater_stack: Vec::new(),
            component_keys: Deduper::new(),
            disambiguate_scroll_keys: has_conditional_sibling_scroll_views(&screen.root),
            component: None,
        };
        let view = if screen.root.is_hidden_everywhere() {
            Expr::call0("View::new")
        } else {
            let body = self.node(&screen.root, overlays, &mut ctx)?;
            if let Some(cond) = visibility_condition(&screen.root) {
                Expr::IfElse {
                    cond,
                    then_branch: Box::new(body),
                    else_branch: Box::new(Expr::call0("View::new")),
                }
            } else {
                body
            }
        };
        Ok(LoweredTree {
            view,
            uses_cx: ctx.uses_cx,
            uses_state: ctx.uses_state || self.fields.len() > before,
            needs_theme: ctx.needs_theme,
            uses_outlet: ctx.uses_outlet,
        })
    }

    /// Lowers one node and its children. If the node defines named states
    /// (§1.16), wraps the default subtree and every state variant in a `match`
    /// expression driven by a generated `Signal<Enum>` on `UiState`.
    fn node(
        &mut self,
        node: &WidgetNode,
        overlays: &OverlayPlan,
        ctx: &mut NodeContext,
    ) -> Result<Expr, ExportError> {
        if !node.states.is_empty()
            && let Some(st) = self.idents.node_state(&node.id.0).cloned()
        {
            let scrutinee = if let Some(ref mut scope) = ctx.component {
                let field = scope.comp_field_names.unique(&st.field_base);
                scope.comp_fields.push(UiField {
                    name: field.clone(),
                    ty: format!("Signal<{}>", st.enum_name),
                    init: format!("Signal::new({}::Default)", st.enum_name),
                });
                format!("comp_state.{field}.get()")
            } else {
                let field = self.claim_reaction_field(
                    &st.field_base,
                    &format!("Signal<{}>", st.enum_name),
                    &format!("Signal::new({}::Default)", st.enum_name),
                );
                self.node_state_fields
                    .insert(st.node_id.clone(), field.clone());
                ctx.uses_state = true;
                format!("state.ui.{field}.get()")
            };

            let root_elevated = ctx.is_elevated_overlay_root;
            let mut arms = Vec::with_capacity(st.variants.len() + 1);
            let default_expr = self.node_body(node, overlays, ctx)?;
            arms.push((format!("{}::Default", st.enum_name), default_expr));

            for (state_key, variant_ident) in &st.variants {
                if let Some(variant_node) = node.states.get(state_key) {
                    ctx.is_elevated_overlay_root = root_elevated;
                    let arm_expr = if variant_node.hidden {
                        Expr::call0("View::new")
                    } else {
                        self.node(variant_node, overlays, ctx)?
                    };
                    arms.push((format!("{}::{variant_ident}", st.enum_name), arm_expr));
                }
            }
            ctx.is_elevated_overlay_root = false;

            return Ok(Expr::Match { scrutinee, arms });
        }
        self.node_body(node, overlays, ctx)
    }

    /// Lowers one node's own widget, children, style overrides, and tooltip.
    fn node_body(
        &mut self,
        node: &WidgetNode,
        overlays: &OverlayPlan,
        ctx: &mut NodeContext,
    ) -> Result<Expr, ExportError> {
        // Consume the overlay-root flag before descending into children so
        // only the overlay's root Panel gets `PanelVariant::Elevated`.
        let is_elevated_overlay_root = ctx.is_elevated_overlay_root;
        ctx.is_elevated_overlay_root = false;

        let active_repeater = node
            .repeater
            .as_ref()
            .filter(|r| node.widget.is_container() && !r.collection.trim().is_empty());

        let visible_children: Vec<&WidgetNode> =
            if let Widget::ComponentInstance { component_id, .. } = &node.widget {
                let accepts_slot = self
                    .lowered_component_by_id
                    .get(component_id)
                    .and_then(|&i| self.lowered_components.get(i))
                    .is_some_and(|c| c.slot_param.is_some());
                if accepts_slot {
                    node.children
                        .iter()
                        .filter(|c| !c.is_hidden_everywhere())
                        .collect()
                } else {
                    Vec::new()
                }
            } else {
                node.children
                    .iter()
                    .filter(|c| !c.is_hidden_everywhere())
                    .collect()
            };
        let has_slot_child = active_repeater.is_none()
            && ctx.component.is_some()
            && visible_children
                .iter()
                .any(|c| matches!(c.widget, Widget::ComponentSlot));
        let sole_slot_child = has_slot_child
            && visible_children.len() == 1
            && !visible_children[0].visibility_varies_responsively()
            && !has_prop_visibility(visible_children[0], ctx);
        let any_child_resp_vis = active_repeater.is_none()
            && visible_children
                .iter()
                .any(|c| c.visibility_varies_responsively());
        let any_child_prop_vis = active_repeater.is_none()
            && visible_children.iter().any(|c| has_prop_visibility(c, ctx));
        let has_resp_layout = node.supports_direction_override()
            && node.responsive.values().any(|ov| ov.has_layout_override());
        let has_resp_builder = responsive_touches_widget_builder(node);

        let wrap_shell_children = ctx.is_shell
            && !ctx.in_shell_chrome
            && ctx.component.is_none()
            && !ctx.in_repeater
            && node_contains_outlet(node);

        // Fast path: no dynamic child visibility, mixed ComponentSlot siblings,
        // responsive layout, or builder-level overrides.
        // Produces byte-identical output for projects without responsive overrides.
        if !any_child_resp_vis
            && !any_child_prop_vis
            && (!has_slot_child || sole_slot_child)
            && !has_resp_layout
            && !has_resp_builder
        {
            let children = if sole_slot_child {
                let slot_var = ctx
                    .claim_slot_param()
                    .unwrap_or_else(|| "children".to_string());
                ChildrenExpr::Slot(slot_var)
            } else if let Some(rep) = active_repeater {
                let (expr, toolbar_expr) =
                    self.lower_repeater_children(rep, visible_children, overlays, ctx)?;
                ChildrenExpr::Iter { expr, toolbar_expr }
            } else {
                let static_children: Vec<Expr> = visible_children
                    .into_iter()
                    .map(|c| self.lower_child_node(c, wrap_shell_children, overlays, ctx))
                    .collect::<Result<_, _>>()?;
                ChildrenExpr::Static(static_children)
            };

            let mut wired = WiredEvents::new(
                node,
                ctx.screen,
                self.idents,
                self.is_adaptive,
                self.transitions,
                overlays,
                &self.windows,
                ctx.component.as_mut(),
            )?;
            if wired.uses_cx() {
                ctx.uses_cx = true;
            }
            if wired.uses_state() {
                ctx.uses_state = true;
            }
            ctx.is_elevated_overlay_root = is_elevated_overlay_root;
            let expr = self.widget(node, children, &mut wired, ctx)?;
            ctx.is_elevated_overlay_root = false;
            wired.finish()?;

            let style_stmts = self.responsive_style_stmts(node, ctx);
            let expr = match style_closure(&style_stmts) {
                Some(closure) => expr.method("with_style", vec![closure]),
                None => expr,
            };
            let expr = self.apply_node_texture_mask(expr, node);

            let expr = match self.tier_binding(&node.style, node) {
                Some(stmt) => {
                    ctx.needs_theme = true;
                    Expr::Block {
                        stmts: vec![stmt],
                        tail: Box::new(expr),
                    }
                }
                None => expr,
            };

            return Ok(wrap_direction(
                node,
                wrap_control_size(node, wrap_tooltip(node, apply_accessibility(node, expr))),
            ));
        }

        // Dynamic / responsive path (§1.10 + component slots & visibility props):
        // hoist children into local bindings so subtrees are never duplicated.
        let children_var = if ctx.component.is_some() {
            "child_views"
        } else {
            "children"
        };
        let mut prelude: Vec<BlockStmt> = Vec::new();
        let mut hoisted_children = false;

        let children_vec: Vec<Expr> = if any_child_resp_vis
            || any_child_prop_vis
            || (has_slot_child && !sole_slot_child)
        {
            hoisted_children = true;
            prelude.push(BlockStmt::Raw(format!(
                "let mut {children_var} = Vec::new();"
            )));
            for child in visible_children {
                let cond = combined_visibility_cond(child, ctx);
                if matches!(child.widget, Widget::ComponentSlot) {
                    if let Some(slot_var) = ctx.claim_slot_param() {
                        let ext_stmt = BlockStmt::Expr(Expr::call(
                            format!("{children_var}.extend"),
                            vec![Expr::atom(slot_var)],
                        ));
                        if let Some(c) = cond {
                            prelude.push(BlockStmt::If {
                                cond: c,
                                body: vec![ext_stmt],
                            });
                        } else {
                            prelude.push(ext_stmt);
                        }
                    }
                } else {
                    let lowered =
                        self.lower_child_node(child, wrap_shell_children, overlays, ctx)?;
                    let push_stmt =
                        BlockStmt::Expr(Expr::call(format!("{children_var}.push"), vec![lowered]));
                    if let Some(c) = cond {
                        prelude.push(BlockStmt::If {
                            cond: c,
                            body: vec![push_stmt],
                        });
                    } else {
                        prelude.push(push_stmt);
                    }
                }
            }
            Vec::new()
        } else if let Some(rep) = active_repeater {
            hoisted_children = true;
            let (iter_expr, _) =
                self.lower_repeater_children(rep, visible_children, overlays, ctx)?;
            prelude.push(BlockStmt::Let {
                name: children_var.to_string(),
                value: iter_expr,
            });
            Vec::new()
        } else if sole_slot_child {
            hoisted_children = true;
            let slot_var = ctx
                .claim_slot_param()
                .unwrap_or_else(|| "children".to_string());
            prelude.push(BlockStmt::Raw(format!("let {children_var} = {slot_var};")));
            Vec::new()
        } else {
            visible_children
                .into_iter()
                .map(|c| self.lower_child_node(c, wrap_shell_children, overlays, ctx))
                .collect::<Result<_, _>>()?
        };

        ctx.is_elevated_overlay_root = is_elevated_overlay_root;
        let widget_expr = if has_resp_layout {
            self.lower_responsive_layout_widget(
                node,
                children_vec,
                hoisted_children,
                children_var,
                &mut prelude,
                overlays,
                ctx,
            )?
        } else if has_resp_builder {
            self.lower_responsive_builder_widget(
                node,
                children_vec,
                hoisted_children,
                children_var,
                &mut prelude,
                overlays,
                ctx,
            )?
        } else {
            // Only child visibility or slot splicing varied; container uses `children_var`.
            self.lower_container_with_hoisted_children(node, children_var, overlays, ctx)?
        };
        ctx.is_elevated_overlay_root = false;

        let style_stmts = self.responsive_style_stmts(node, ctx);
        let style_cl = style_closure(&style_stmts);

        let expr = if prelude.is_empty() {
            let e = match style_cl {
                Some(closure) => {
                    if matches!(
                        widget_expr,
                        Expr::Match { .. }
                            | Expr::Block { .. }
                            | Expr::StmtsBlock { .. }
                            | Expr::IfElse { .. }
                    ) {
                        Expr::StmtsBlock {
                            stmts: vec![BlockStmt::Let {
                                name: "view".to_string(),
                                value: widget_expr,
                            }],
                            tail: Box::new(Expr::atom("view").method("with_style", vec![closure])),
                        }
                    } else {
                        widget_expr.method("with_style", vec![closure])
                    }
                }
                None => widget_expr,
            };
            let e = self.apply_node_texture_mask(e, node);
            if !has_resp_builder && let Some(stmt) = self.tier_binding(&node.style, node) {
                ctx.needs_theme = true;
                Expr::Block {
                    stmts: vec![stmt],
                    tail: Box::new(e),
                }
            } else {
                e
            }
        } else {
            if !has_resp_builder && let Some(stmt) = self.tier_binding(&node.style, node) {
                ctx.needs_theme = true;
                prelude.insert(0, BlockStmt::Raw(stmt));
            }
            let tail = match style_cl {
                Some(closure) => {
                    prelude.push(BlockStmt::Let {
                        name: "view".to_string(),
                        value: widget_expr,
                    });
                    Expr::atom("view").method("with_style", vec![closure])
                }
                None => widget_expr,
            };
            let tail = self.apply_node_texture_mask(tail, node);
            Expr::StmtsBlock {
                stmts: prelude,
                tail: Box::new(tail),
            }
        };

        Ok(wrap_direction(
            node,
            wrap_control_size(node, wrap_tooltip(node, apply_accessibility(node, expr))),
        ))
    }

    /// Lowers a container child, wrapping reactive App Shell chrome siblings
    /// in `component("shell.<name>", ...)` so shell updates do not rebuild the
    /// `NavigationStack` or active screen.
    fn lower_child_node(
        &mut self,
        child: &WidgetNode,
        wrap_shell_children: bool,
        overlays: &OverlayPlan,
        ctx: &mut NodeContext,
    ) -> Result<Expr, ExportError> {
        if wrap_shell_children
            && !node_contains_outlet(child)
            && !matches!(child.widget, Widget::Spacer { .. } | Widget::Divider { .. })
        {
            self.lower_shell_chrome_child(child, overlays, ctx)
        } else {
            self.node(child, overlays, ctx)
        }
    }

    /// Lowers one App Shell chrome subtree and wraps it in `component(...)`
    /// whenever it reads `state` (nav highlight, `UiState` controls, slots, or
    /// repeaters), isolating shell chrome from the `RouteOutlet` screen.
    fn lower_shell_chrome_child(
        &mut self,
        child: &WidgetNode,
        overlays: &OverlayPlan,
        ctx: &mut NodeContext,
    ) -> Result<Expr, ExportError> {
        let prev_uses_cx = ctx.uses_cx;
        let prev_uses_state = ctx.uses_state;
        let prev_needs_theme = ctx.needs_theme;
        let prev_state_is_owned = ctx.state_is_owned;
        let prev_in_shell_chrome = ctx.in_shell_chrome;

        ctx.uses_cx = false;
        ctx.uses_state = false;
        ctx.needs_theme = false;
        ctx.state_is_owned = true;
        ctx.in_shell_chrome = true;

        let expr = self.node(child, overlays, ctx)?;

        let child_uses_cx = ctx.uses_cx || expr_uses_ident(&expr, "cx");
        let child_uses_state = ctx.uses_state || expr_uses_ident(&expr, "state");
        let child_needs_theme = ctx.needs_theme;

        ctx.uses_cx = prev_uses_cx || child_uses_cx;
        ctx.uses_state = prev_uses_state || child_uses_state;
        ctx.state_is_owned = prev_state_is_owned;
        ctx.in_shell_chrome = prev_in_shell_chrome;

        if child_uses_state || child_uses_cx {
            ctx.needs_theme = prev_needs_theme;
            let stem = field_ident(child.display_name());
            let key = ctx.component_keys.unique(&format!("shell.{stem}"));
            let mut captures = Vec::new();
            if child_uses_cx {
                captures.push("let cx = cx.clone();".to_string());
            }
            if child_uses_state {
                captures.push("let state = state.clone();".to_string());
            }
            Ok(wrap_in_component_call(
                string(&key),
                expr,
                captures,
                child_needs_theme,
            ))
        } else {
            ctx.needs_theme = prev_needs_theme || child_needs_theme;
            Ok(expr)
        }
    }

    /// Lowers a repeater container's template children into `(iter_expr, toolbar_iter_expr)`.
    ///
    /// Outside reusable component definitions (`ctx.component.is_none()`), each
    /// template child is wrapped in `component(<key>, ...)` so per-item signal
    /// changes patch only that item's subtree instead of rebuilding the screen.
    fn lower_repeater_children(
        &mut self,
        rep: &crate::description::RepeaterBinding,
        visible_children: Vec<&WidgetNode>,
        overlays: &OverlayPlan,
        ctx: &mut NodeContext,
    ) -> Result<(Expr, Expr), ExportError> {
        let collection = rep.collection.trim();
        if collection == "state" || collection.starts_with("state.") {
            ctx.uses_state = true;
        }
        let raw_var = rep.item_var.trim();
        let item_var = if raw_var.is_empty() { "item" } else { raw_var };
        let key_field = rep.key.as_deref().map(str::trim).filter(|k| !k.is_empty());

        let visible_count = visible_children.len();
        if visible_count == 0 {
            return Ok((Expr::Vector(Vec::new()), Expr::Vector(Vec::new())));
        }

        // Reusable `ComponentDef` bodies can be instantiated multiple times on
        // the same screen and may capture borrowed `&str` props, so keep plain
        // keyed iteration there to avoid cross-instance registry collisions.
        if ctx.component.is_some() {
            let prev_in_rep = ctx.in_repeater;
            ctx.in_repeater = true;
            let template_children: Vec<Expr> = visible_children
                .into_iter()
                .enumerate()
                .map(|(idx, c)| {
                    let mut expr = self.node(c, overlays, ctx)?;
                    if let Some(key) = key_field {
                        let key_expr = if visible_count == 1 {
                            format!("format!(\"{{}}\", {item_var}.{key})")
                        } else {
                            format!("format!(\"{{}}-{idx}\", {item_var}.{key})")
                        };
                        expr = expr.method("key", vec![Expr::atom(key_expr)]);
                    }
                    Ok(expr)
                })
                .collect::<Result<_, ExportError>>()?;
            ctx.in_repeater = prev_in_rep;
            let params = format!("|{item_var}|");
            let expr = build_repeater_iter(
                collection,
                &params,
                false,
                false,
                template_children.clone(),
                false,
            );
            let toolbar_expr =
                build_repeater_iter(collection, &params, false, false, template_children, true);
            return Ok((expr, toolbar_expr));
        }

        let is_state_signal = super::idents::state_repeater_field(collection).is_some();
        let use_into_iter = is_state_signal && visible_count == 1;
        let idx_var = key_field
            .is_none()
            .then(|| choose_repeater_idx_var(item_var, &ctx.repeater_stack));
        let own_key_expr = match (key_field, idx_var.as_deref()) {
            (Some(k), _) => format!("{item_var}.{k}"),
            (None, Some(idx)) => idx.to_string(),
            (None, None) => "idx".to_string(),
        };
        let prefix = if ctx.repeater_stack.is_empty() {
            let base = format!("{}.{}", ctx.screen_slug, field_ident(item_var));
            ctx.component_keys.unique(&base)
        } else {
            ctx.component_keys.unique(&field_ident(item_var))
        };

        let prev_in_rep = ctx.in_repeater;
        ctx.in_repeater = true;
        let mut any_child_used_item = false;
        let mut wrapped_children: Vec<Expr> = Vec::with_capacity(visible_count);

        for (child_idx, c) in visible_children.into_iter().enumerate() {
            let key_fmt = build_repeater_key_format(
                &ctx.repeater_stack,
                &prefix,
                &own_key_expr,
                child_idx,
                visible_count,
            );

            ctx.repeater_stack.push(RepeaterFrame {
                item_var: item_var.to_string(),
                prefix: prefix.clone(),
                key_expr: own_key_expr.clone(),
            });
            let prev_uses_cx = ctx.uses_cx;
            let prev_uses_state = ctx.uses_state;
            let prev_needs_theme = ctx.needs_theme;
            let prev_state_is_owned = ctx.state_is_owned;

            ctx.uses_cx = false;
            ctx.uses_state = false;
            ctx.needs_theme = false;
            ctx.state_is_owned = true;

            let child_expr = self.node(c, overlays, ctx)?;

            let child_uses_cx = ctx.uses_cx || expr_uses_ident(&child_expr, "cx");
            let child_uses_state = ctx.uses_state || expr_uses_ident(&child_expr, "state");
            let child_needs_theme = ctx.needs_theme;

            ctx.uses_cx = prev_uses_cx || child_uses_cx;
            ctx.uses_state = prev_uses_state || child_uses_state;
            ctx.needs_theme = prev_needs_theme;
            ctx.state_is_owned = prev_state_is_owned;
            ctx.repeater_stack.pop();

            let uses_own_item = expr_uses_ident(&child_expr, item_var);
            any_child_used_item |= uses_own_item;

            let mut captures: Vec<String> = Vec::new();
            if child_uses_cx {
                captures.push("let cx = cx.clone();".to_string());
            }
            if child_uses_state {
                captures.push("let state = state.clone();".to_string());
            }
            for frame in &ctx.repeater_stack {
                if expr_uses_ident(&child_expr, &frame.item_var) {
                    captures.push(format!(
                        "let {} = {}.clone();",
                        frame.item_var, frame.item_var
                    ));
                }
            }
            if !use_into_iter && uses_own_item {
                captures.push(format!("let {item_var} = {item_var}.clone();"));
            }

            wrapped_children.push(wrap_in_component_call(
                Expr::atom(key_fmt),
                child_expr,
                captures,
                child_needs_theme,
            ));
        }

        ctx.in_repeater = prev_in_rep;

        let item_param = if key_field.is_some() || any_child_used_item {
            item_var.to_string()
        } else {
            format!("_{item_var}")
        };
        let params = match idx_var.as_deref() {
            Some(idx) => format!("|({idx}, {item_param})|"),
            None => format!("|{item_param}|"),
        };
        let enumerate = idx_var.is_some();

        let expr = build_repeater_iter(
            collection,
            &params,
            use_into_iter,
            enumerate,
            wrapped_children.clone(),
            false,
        );
        let toolbar_expr = build_repeater_iter(
            collection,
            &params,
            use_into_iter,
            enumerate,
            wrapped_children,
            true,
        );
        Ok((expr, toolbar_expr))
    }

    /// Lowers a container whose children were already built into `let mut <children_var>`.
    fn lower_container_with_hoisted_children(
        &mut self,
        node: &WidgetNode,
        children_var: &str,
        overlays: &OverlayPlan,
        ctx: &mut NodeContext,
    ) -> Result<Expr, ExportError> {
        let mut wired = WiredEvents::new(
            node,
            ctx.screen,
            self.idents,
            self.is_adaptive,
            self.transitions,
            overlays,
            &self.windows,
            ctx.component.as_mut(),
        )?;
        if wired.uses_cx() {
            ctx.uses_cx = true;
        }
        if wired.uses_state() {
            ctx.uses_state = true;
        }
        let expr = match &node.widget {
            Widget::VStack { gap } => self.stack_arg("vstack", *gap, Expr::atom(children_var)),
            Widget::HStack { gap } => self.stack_arg("hstack", *gap, Expr::atom(children_var)),
            Widget::ZStack => Expr::call("zstack", vec![Expr::atom(children_var)]).method0("build"),
            Widget::ScrollView => {
                let key_prefix = scroll_view_key_prefix(node, ctx);
                let content = Expr::call("vstack", vec![Expr::atom(children_var)]).method0("build");
                self.build_scroll_view_expr(content, &node.style, key_prefix.as_deref())
            }
            Widget::Panel { glass } => {
                let mut e = Expr::call0("panel");
                if let Some(mat_expr) = node
                    .style
                    .material
                    .as_ref()
                    .and_then(|r| self.material_expr(r))
                {
                    e = e.method("material", vec![Expr::atom(mat_expr)]);
                } else if let Some(blur) = glass {
                    e = e.method("glass", vec![num(*blur)]);
                } else if ctx.is_elevated_overlay_root {
                    e = e.method("variant", vec![Expr::atom("PanelVariant::Elevated")]);
                }
                e.method("build", vec![Expr::atom(children_var)])
            }
            Widget::SplitView { ratio, vertical } => {
                let mut e = Expr::call(
                    "split_view",
                    vec![
                        Expr::atom(format!(
                            "{children_var}.first().cloned().unwrap_or_else(View::new)"
                        )),
                        Expr::atom(format!(
                            "{children_var}.get(1).cloned().unwrap_or_else(View::new)"
                        )),
                    ],
                );
                if *vertical {
                    e = e.method0("vertical");
                }
                e.method("initial_ratio", vec![num(*ratio)])
                    .method0("build")
            }
            _ => self.widget(
                node,
                ChildrenExpr::Slot(children_var.to_string()),
                &mut wired,
                ctx,
            )?,
        };
        wired.finish()?;
        Ok(expr)
    }

    /// Lowers `VStack` / `HStack` / `SplitView` / `Divider` when responsive
    /// layout overrides (`direction`, `gap`, `split_ratio`) are present (§1.10).
    #[allow(clippy::too_many_arguments)]
    fn lower_responsive_layout_widget(
        &mut self,
        node: &WidgetNode,
        children: Vec<Expr>,
        hoisted_children: bool,
        children_var: &str,
        prelude: &mut Vec<BlockStmt>,
        overlays: &OverlayPlan,
        ctx: &mut NodeContext,
    ) -> Result<Expr, ExportError> {
        let wired = WiredEvents::new(
            node,
            ctx.screen,
            self.idents,
            self.is_adaptive,
            self.transitions,
            overlays,
            &self.windows,
            ctx.component.as_mut(),
        )?;
        if wired.uses_cx() {
            ctx.uses_cx = true;
        }
        if wired.uses_state() {
            ctx.uses_state = true;
        }
        wired.finish()?;

        match &node.widget {
            Widget::VStack { .. } | Widget::HStack { .. } => {
                if !hoisted_children {
                    prelude.push(BlockStmt::Let {
                        name: children_var.to_string(),
                        value: Expr::Vector(children),
                    });
                }
                let build_arm = |class: ResponsiveSizeClass| -> Expr {
                    let eff = node.effective_widget(class);
                    match eff.as_ref() {
                        Widget::HStack { gap } => {
                            self.stack_arg("hstack", *gap, Expr::atom(children_var))
                        }
                        Widget::VStack { gap } => {
                            self.stack_arg("vstack", *gap, Expr::atom(children_var))
                        }
                        _ => self.stack_arg("vstack", None, Expr::atom(children_var)),
                    }
                };
                Ok(responsive_match_expr(build_arm))
            }
            Widget::SplitView { .. } => {
                if hoisted_children {
                    prelude.push(BlockStmt::Raw(format!(
                        "let mut panes = {children_var}.into_iter();"
                    )));
                    prelude.push(BlockStmt::Raw(
                        "let first = panes.next().unwrap_or_else(View::new);".to_string(),
                    ));
                    prelude.push(BlockStmt::Raw(
                        "let second = panes.next().unwrap_or_else(View::new);".to_string(),
                    ));
                } else {
                    let (first, second) = split_panes(children);
                    prelude.push(BlockStmt::Let {
                        name: "first".to_string(),
                        value: first,
                    });
                    prelude.push(BlockStmt::Let {
                        name: "second".to_string(),
                        value: second,
                    });
                }
                let build_arm = |class: ResponsiveSizeClass| -> Expr {
                    let eff = node.effective_widget(class);
                    let (ratio, vertical) = match eff.as_ref() {
                        Widget::SplitView { ratio, vertical } => (*ratio, *vertical),
                        _ => (0.5, false),
                    };
                    let mut e = Expr::call(
                        "split_view",
                        vec![Expr::atom("first"), Expr::atom("second")],
                    );
                    if vertical {
                        e = e.method0("vertical");
                    }
                    e.method("initial_ratio", vec![num(ratio)]).method0("build")
                };
                Ok(responsive_match_expr(build_arm))
            }
            Widget::Divider {
                thickness, color, ..
            } => {
                let thickness = *thickness;
                let color_expr = self.bound_color_expr(node, "color", color.as_ref(), ctx);
                let build_arm = |class: ResponsiveSizeClass| -> Expr {
                    let eff = node.effective_widget(class);
                    let vertical = matches!(eff.as_ref(), Widget::Divider { vertical: true, .. });
                    let mut e = if vertical {
                        Expr::call0("Divider::vertical")
                    } else {
                        Expr::call0("divider")
                    };
                    if let Some(t) = thickness {
                        e = e.method("thickness", vec![num(t)]);
                    }
                    if let Some(ref c) = color_expr {
                        e = e.method("color", vec![c.clone()]);
                    }
                    e.method0("build")
                };
                Ok(responsive_match_expr(build_arm))
            }
            _ => unreachable!("only stack/split/divider support layout overrides"),
        }
    }

    /// Lowers a widget whose responsive overrides touch builder-level style
    /// properties (`Label` typography/color, control `font_size`/`disabled`,
    /// or `Panel::material`) (§1.10).
    #[allow(clippy::too_many_arguments)]
    fn lower_responsive_builder_widget(
        &mut self,
        node: &WidgetNode,
        children: Vec<Expr>,
        hoisted_children: bool,
        children_var: &str,
        prelude: &mut Vec<BlockStmt>,
        overlays: &OverlayPlan,
        ctx: &mut NodeContext,
    ) -> Result<Expr, ExportError> {
        if matches!(node.widget, Widget::Panel { .. }) {
            if !hoisted_children {
                prelude.push(BlockStmt::Let {
                    name: children_var.to_string(),
                    value: Expr::Vector(children),
                });
            }
            let glass = match node.widget {
                Widget::Panel { glass } => glass,
                _ => None,
            };
            let elevated_root = ctx.is_elevated_overlay_root;
            let build_arm = |class: ResponsiveSizeClass| -> Expr {
                let eff_style = node.effective_style(class);
                let mut e = Expr::call0("panel");
                if let Some(mat_expr) = eff_style
                    .material
                    .as_ref()
                    .and_then(|r| self.material_expr(r))
                {
                    e = e.method("material", vec![Expr::atom(mat_expr)]);
                } else if let Some(blur) = glass {
                    e = e.method("glass", vec![num(blur)]);
                } else if elevated_root {
                    e = e.method("variant", vec![Expr::atom("PanelVariant::Elevated")]);
                }
                e.method("build", vec![Expr::atom(children_var)])
            };
            return Ok(responsive_match_expr(build_arm));
        }

        if matches!(node.widget, Widget::ScrollView) {
            if !hoisted_children {
                prelude.push(BlockStmt::Let {
                    name: children_var.to_string(),
                    value: Expr::Vector(children),
                });
            }
            let key_prefix = scroll_view_key_prefix(node, ctx);
            let build_arm = |class: ResponsiveSizeClass| -> Expr {
                let eff_style = node.effective_style(class);
                let content = Expr::call("vstack", vec![Expr::atom(children_var)]).method0("build");
                self.build_scroll_view_expr(content, &eff_style, key_prefix.as_deref())
            };
            return Ok(responsive_match_expr(build_arm));
        }

        // Non-container leaf widget (Label, Button, etc.): lower per size class
        // with its merged style and group identical arms.
        let mut arms_by_class: Vec<(ResponsiveSizeClass, Expr)> = Vec::with_capacity(3);
        for class in ResponsiveSizeClass::ALL {
            let mut variant = node.clone();
            variant.style = node.effective_style(class).into_owned();
            let mut wired = WiredEvents::new(
                &variant,
                ctx.screen,
                self.idents,
                self.is_adaptive,
                self.transitions,
                overlays,
                &self.windows,
                ctx.component.as_mut(),
            )?;
            if wired.uses_cx() {
                ctx.uses_cx = true;
            }
            if wired.uses_state() {
                ctx.uses_state = true;
            }
            let mut e = self.widget(&variant, ChildrenExpr::Static(Vec::new()), &mut wired, ctx)?;
            wired.finish()?;
            if let Some(stmt) = self.tier_binding(&variant.style, &variant) {
                ctx.needs_theme = true;
                e = Expr::Block {
                    stmts: vec![stmt],
                    tail: Box::new(e),
                };
            }
            arms_by_class.push((class, e));
        }
        Ok(fold_responsive_arms(arms_by_class))
    }

    /// Attaches `.texture_mask_image(...)` or `.texture_mask_image_config(...)`
    /// for a single resolved [`TextureMaskStyle`].
    fn texture_mask_expr(&mut self, expr: Expr, mask: &TextureMaskStyle) -> Expr {
        let Some((const_name, is_svg)) = self.claim_image_asset(&mask.source) else {
            return expr;
        };
        if is_svg {
            return expr;
        }
        if mask.is_default_config() {
            return expr.method("texture_mask_image", vec![Expr::atom(const_name)]);
        }
        let mut cfg = Expr::call("TextureMaskConfig::default", vec![]);
        if !mask.fit.is_default() {
            cfg = cfg.method("fit", vec![Expr::atom(mask.fit.rust_expr())]);
        }
        if mask.mode == TextureMaskMode::Luminance {
            cfg = cfg.method("luminance", vec![]);
        }
        if mask.offset[0].abs() >= 1e-4 || mask.offset[1].abs() >= 1e-4 {
            cfg = cfg.method(
                "offset",
                vec![
                    Expr::atom(float(mask.offset[0])),
                    Expr::atom(float(mask.offset[1])),
                ],
            );
        }
        if mask.invert {
            cfg = cfg.method("invert", vec![]);
        }
        if mask.blur_radius > 0.0 {
            cfg = cfg.method("blur", vec![Expr::atom(float(mask.blur_radius))]);
        }
        expr.method(
            "texture_mask_image_config",
            vec![Expr::atom(const_name), cfg],
        )
    }

    /// Attaches base or responsive `NodeStyle::texture_mask` calls onto `expr`.
    fn apply_node_texture_mask(&mut self, expr: Expr, node: &WidgetNode) -> Expr {
        let has_resp_mask = node
            .responsive
            .values()
            .any(|ov| ov.style.texture_mask.is_some());
        if !has_resp_mask {
            let Some(mask) = node.style.texture_mask.as_ref() else {
                return expr;
            };
            if matches!(
                expr,
                Expr::Match { .. }
                    | Expr::Block { .. }
                    | Expr::StmtsBlock { .. }
                    | Expr::IfElse { .. }
            ) {
                let masked = self.texture_mask_expr(Expr::atom("view"), mask);
                if masked == Expr::atom("view") {
                    return expr;
                }
                return Expr::StmtsBlock {
                    stmts: vec![BlockStmt::Let {
                        name: "view".to_string(),
                        value: expr,
                    }],
                    tail: Box::new(masked),
                };
            }
            return self.texture_mask_expr(expr, mask);
        }

        let mut arms_by_class = Vec::with_capacity(ResponsiveSizeClass::ALL.len());
        let mut any_applied = false;
        for class in ResponsiveSizeClass::ALL {
            let eff_mask = node
                .responsive_override(class)
                .and_then(|ov| ov.style.texture_mask.as_ref())
                .or(node.style.texture_mask.as_ref());
            let arm = match eff_mask {
                Some(mask) => {
                    let m = self.texture_mask_expr(Expr::atom("view"), mask);
                    if m != Expr::atom("view") {
                        any_applied = true;
                    }
                    m
                }
                None => Expr::atom("view"),
            };
            arms_by_class.push((class, arm));
        }
        if !any_applied {
            return expr;
        }
        Expr::StmtsBlock {
            stmts: vec![BlockStmt::Let {
                name: "view".to_string(),
                value: expr,
            }],
            tail: Box::new(fold_responsive_arms(arms_by_class)),
        }
    }

    /// Combines base `NodeStyle` statements with any per-size-class `NodeStyle`
    /// overrides inside a `match width_class()` statement (§1.10).
    fn responsive_style_stmts(&mut self, node: &WidgetNode, ctx: &mut NodeContext) -> Vec<String> {
        let mut stmts = self.style_stmts(&node.style, None, node, ctx);
        let mut class_blocks: Vec<(ResponsiveSizeClass, Vec<String>)> = Vec::new();
        for class in ResponsiveSizeClass::ALL {
            if let Some(ov) = node.responsive_override(class)
                && !ov.style.is_empty()
            {
                let ov_stmts = self.style_stmts(&ov.style, Some(&node.style), node, ctx);
                if !ov_stmts.is_empty() {
                    class_blocks.push((class, ov_stmts));
                }
            }
        }
        if class_blocks.is_empty() {
            return stmts;
        }
        let mut match_src = String::from("match width_class() {\n");
        for (class, arm_stmts) in &class_blocks {
            match_src.push_str(&format!("    {} => {{\n", class.rust_variant()));
            for s in arm_stmts {
                match_src.push_str(&format!("        {s}\n"));
            }
            match_src.push_str("    }\n");
        }
        if class_blocks.len() < ResponsiveSizeClass::ALL.len() {
            match_src.push_str("    _ => {}\n");
        }
        match_src.push('}');
        stmts.push(match_src);
        stmts
    }

    /// Emits `vstack(arg).gap(..).build()` or `hstack(arg).gap(..).build()`.
    fn stack_arg(&self, name: &str, gap: Option<f32>, children_arg: Expr) -> Expr {
        let mut e = Expr::call(name, vec![children_arg]);
        if let Some(g) = gap {
            e = e.method("gap", vec![Expr::atom(self.space(g))]);
        }
        e.method0("build")
    }

    /// Lowers a widget to its builder chain, consuming the events it can carry.
    fn widget(
        &mut self,
        node: &WidgetNode,
        children: ChildrenExpr,
        wired: &mut WiredEvents,
        ctx: &mut NodeContext,
    ) -> Result<Expr, ExportError> {
        let style = &node.style;
        let disabled = matches!(style.disabled, Some(true));
        let expr = match &node.widget {
            // ── Layout ──────────────────────────────────────────────────
            Widget::VStack { gap } => self.stack_with_token(
                "vstack",
                *gap,
                style.tokens.gap.as_deref(),
                children.into_vec_expr(),
            ),
            Widget::HStack { gap } => self.stack_with_token(
                "hstack",
                *gap,
                style.tokens.gap.as_deref(),
                children.into_vec_expr(),
            ),
            Widget::ZStack => Expr::call("zstack", vec![children.into_vec_expr()]).method0("build"),
            Widget::Spacer { min_size } => match min_size {
                Some(min) => Expr::call0("spacer")
                    .method("min", vec![num(*min)])
                    .method0("build"),
                None => Expr::call0("spacer").method0("build"),
            },
            Widget::RouteOutlet => {
                if ctx.is_shell && !ctx.uses_outlet {
                    ctx.uses_outlet = true;
                    Expr::atom("outlet")
                } else {
                    Expr::call0("View::new")
                }
            }
            Widget::ComponentSlot => {
                if let Some(slot_var) = ctx.claim_slot_param() {
                    Expr::call("vstack", vec![Expr::atom(slot_var)]).method0("build")
                } else {
                    Expr::call0("View::new")
                }
            }
            Widget::ComponentInstance {
                component_id,
                overrides,
            } => {
                let Some(callee) = self
                    .lowered_component_by_id
                    .get(component_id)
                    .and_then(|&i| self.lowered_components.get(i))
                    .cloned()
                else {
                    wired.clear();
                    self.placeholders = true;
                    return Ok(not_yet_exportable("Component", &component_id.0));
                };
                let def_props = self
                    .components_by_id
                    .get(component_id)
                    .map(|d| d.props.clone())
                    .unwrap_or_default();

                let mut args: Vec<Expr> = Vec::new();
                if callee.uses_cx {
                    ctx.uses_cx = true;
                    args.push(Expr::atom(if ctx.state_is_owned { "&cx" } else { "cx" }));
                }
                if callee.uses_state {
                    ctx.uses_state = true;
                    args.push(Expr::atom(if ctx.state_is_owned {
                        "&state"
                    } else {
                        "state"
                    }));
                }
                if !callee.state_fields.is_empty() {
                    if ctx.in_repeater {
                        args.push(Expr::atom(format!("&{}::new()", callee.state_struct)));
                    } else {
                        let field = self.claim(
                            node,
                            ctx,
                            &callee.state_struct,
                            &format!("{}::new()", callee.state_struct),
                        );
                        args.push(Expr::atom(format!("&{field}")));
                    }
                }

                for prop_def in &def_props {
                    let arg_expr = if let Some((outer_param, _)) =
                        resolve_prop_param(node, &prop_def.name, ctx)
                    {
                        Expr::atom(outer_param)
                    } else if let Some(raw_binding) = bound_expr(node, &prop_def.name) {
                        match prop_def.kind {
                            ComponentPropKind::String { .. }
                            | ComponentPropKind::Enum { .. }
                            | ComponentPropKind::Image { .. } => {
                                Expr::atom(format!("&{raw_binding}"))
                            }
                            ComponentPropKind::Bool { .. }
                            | ComponentPropKind::F32 { .. }
                            | ComponentPropKind::Color { .. } => Expr::atom(raw_binding),
                            ComponentPropKind::Icon { .. } => Expr::atom(format!(
                                "IconSource::glyph({raw_binding}.chars().next().unwrap_or('?'))"
                            )),
                        }
                    } else {
                        let val = overrides
                            .get(&prop_def.name)
                            .filter(|v| prop_def.kind.accepts(v))
                            .cloned()
                            .unwrap_or_else(|| prop_def.kind.default_value());
                        match (&prop_def.kind, val) {
                            (
                                ComponentPropKind::String { .. }
                                | ComponentPropKind::Enum { .. }
                                | ComponentPropKind::Image { .. },
                                ComponentPropValue::String(s),
                            ) => string(&s),
                            (ComponentPropKind::Bool { .. }, ComponentPropValue::Bool(b)) => {
                                Expr::atom(b.to_string())
                            }
                            (ComponentPropKind::F32 { .. }, ComponentPropValue::F32(f)) => num(f),
                            (ComponentPropKind::Color { .. }, ComponentPropValue::String(s)) => {
                                let cv = ColorValue(s);
                                self.color_expr(Some(&cv), ctx)
                                    .unwrap_or_else(|| Expr::atom("Color::TRANSPARENT"))
                            }
                            (ComponentPropKind::Icon { .. }, ComponentPropValue::String(s)) => {
                                self.lower_icon_source(&s)
                            }
                            (_, ComponentPropValue::Bool(b)) => Expr::atom(b.to_string()),
                            (_, ComponentPropValue::F32(f)) => num(f),
                            (_, ComponentPropValue::String(s)) => string(&s),
                        }
                    };
                    args.push(arg_expr);
                }

                for (ev_name, _, _, _) in &callee.events {
                    let cb_expr = match wired.take(ev_name) {
                        Some(event) => handler(&event, "move ||"),
                        None => Expr::atom("|| {}"),
                    };
                    args.push(cb_expr);
                }
                // Discard any stale event keys referencing deleted exposed events.
                wired.clear();

                if callee.slot_param.is_some() {
                    args.push(children.into_vec_expr());
                }

                Expr::call(callee.fn_name, args)
            }
            Widget::Divider {
                vertical,
                thickness,
                color,
            } => {
                let mut e = if *vertical {
                    Expr::call0("Divider::vertical")
                } else {
                    Expr::call0("divider")
                };
                if let Some(t) = thickness {
                    e = e.method("thickness", vec![num(*t)]);
                }
                if let Some(c) = self.bound_color_expr(node, "color", color.as_ref(), ctx) {
                    e = e.method("color", vec![c]);
                }
                e.method0("build")
            }

            // ── Containers ──────────────────────────────────────────────
            Widget::ScrollView => {
                let key_prefix = scroll_view_key_prefix(node, ctx);
                let content = Expr::call("vstack", vec![children.into_vec_expr()]).method0("build");
                self.build_scroll_view_expr(content, &node.style, key_prefix.as_deref())
            }
            Widget::SplitView { ratio, vertical } => {
                let (first, second) = match children {
                    ChildrenExpr::Static(list) => split_panes(list),
                    ChildrenExpr::Iter { expr, .. } => (
                        Expr::call("vstack", vec![expr]).method0("build"),
                        Expr::call0("View::new"),
                    ),
                    ChildrenExpr::Slot(var) => (
                        Expr::call("vstack", vec![Expr::atom(var)]).method0("build"),
                        Expr::call0("View::new"),
                    ),
                };
                let mut e = Expr::call("split_view", vec![first, second]);
                if *vertical {
                    e = e.method0("vertical");
                }
                e.method("initial_ratio", vec![num(*ratio)])
                    .method0("build")
            }
            Widget::Panel { glass } => {
                let mut e = Expr::call0("panel");
                if let Some(mat_expr) = node
                    .style
                    .material
                    .as_ref()
                    .and_then(|r| self.material_expr(r))
                {
                    e = e.method("material", vec![Expr::atom(mat_expr)]);
                } else if let Some(blur) = glass {
                    e = e.method("glass", vec![num(*blur)]);
                } else if ctx.is_elevated_overlay_root {
                    e = e.method("variant", vec![Expr::atom("PanelVariant::Elevated")]);
                }
                e.method("build", vec![children.into_vec_expr()])
            }

            // ── Input ───────────────────────────────────────────────────
            Widget::Button {
                text,
                variant,
                icon: icon_name,
            } => {
                let active_variant = self.active_route_variant(node);
                let variant_expr = match active_variant {
                    Some(screen_var) if !matches!(variant, ButtonVariant::Primary) => {
                        ctx.uses_state = true;
                        Expr::IfElse {
                            cond: format!("matches!(state.nav.top(), Some(Screen::{screen_var}))"),
                            then_branch: Box::new(Expr::atom("ButtonVariant::Primary")),
                            else_branch: Box::new(Expr::atom(button_variant(*variant))),
                        }
                    }
                    _ => Expr::atom(button_variant(*variant)),
                };
                let mut e = Expr::call("button", vec![bound_str_ctx(node, "text", text, ctx)])
                    .method("variant", vec![variant_expr]);
                if let Some((icon_param, ComponentPropKind::Icon { .. })) =
                    resolve_prop_param(node, "icon", ctx)
                {
                    e = e.method("icon", vec![Expr::atom(icon_param)]);
                } else if let Some(name) = icon_name.as_deref().filter(|s| !s.trim().is_empty()) {
                    let src = self.lower_icon_source(name);
                    e = e.method("icon", vec![src]);
                }
                if let Some(sc_expr) = self.inline_shortcut_expr(node) {
                    e = e.method("shortcut", vec![Expr::atom(sc_expr)]);
                }
                e = control_typography(e, style);
                if disabled {
                    e = e.method("disabled", vec![Expr::atom("true")]);
                }
                e = e.method0("build");
                match wired.take("on_click") {
                    Some(event) => e.method("on_click", vec![handler(&event, "move ||")]),
                    None => e,
                }
            }
            Widget::Checkbox { label, checked } => {
                let is_scheme_toggle = self.is_adaptive
                    && matches!(
                        node.events.get("on_change"),
                        Some(crate::description::EventAction::ToggleColorScheme)
                    );
                let label_expr = bound_str_ctx(node, "label", label, ctx);
                if is_scheme_toggle && let Some(event) = wired.take("on_change") {
                    let mut e = Expr::call(
                        "checkbox",
                        vec![
                            Expr::atom("preferences().color_scheme.is_dark()"),
                            label_expr,
                        ],
                    );
                    if let Some(a11y) = node.accessibility.effective_label() {
                        e = e.method("a11y_label", vec![string(a11y)]);
                    }
                    if disabled {
                        e = e.method("disabled", vec![Expr::atom("true")]);
                    }
                    e.method0("build")
                        .method("on_click", vec![handler(&event, "move ||")])
                } else if let Some(bound_checked) = bound_opt_val_ctx(node, "checked", None, ctx) {
                    let mut e = Expr::call("checkbox", vec![bound_checked, label_expr]);
                    if let Some(a11y) = node.accessibility.effective_label() {
                        e = e.method("a11y_label", vec![string(a11y)]);
                    }
                    if disabled {
                        e = e.method("disabled", vec![Expr::atom("true")]);
                    }
                    let built = e.method0("build");
                    match wired.take("on_change") {
                        Some(event) => built.method("on_click", vec![handler(&event, "move ||")]),
                        None => built,
                    }
                } else {
                    let field = self.claim(
                        node,
                        ctx,
                        "Signal<bool>",
                        &format!("Signal::new({checked})"),
                    );
                    let mut e = Expr::call(
                        "checkbox",
                        vec![Expr::atom(format!("{field}.get()")), label_expr],
                    );
                    if let Some(a11y) = node.accessibility.effective_label() {
                        e = e.method("a11y_label", vec![string(a11y)]);
                    }
                    if disabled {
                        e = e.method("disabled", vec![Expr::atom("true")]);
                    }
                    // lumina-ui's checkbox reads a bool and leaves the write to the
                    // caller, so the flip is ours to wire (its own doc example).
                    let flip = "sig.update(|v| *v = !*v);".to_string();
                    let mut stmts = vec![format!("let sig = {field}.clone();")];
                    let body = match wired.take("on_change") {
                        Some(event) => {
                            stmts.extend(event.bindings);
                            let mut body_stmts = vec![flip];
                            body_stmts.extend(event.pre_stmts);
                            Expr::Block {
                                stmts: body_stmts,
                                tail: Box::new(Expr::atom(event.call)),
                            }
                        }
                        None => Expr::atom("sig.update(|v| *v = !*v)"),
                    };
                    e.method0("build").method(
                        "on_click",
                        vec![Expr::Block {
                            stmts,
                            tail: Box::new(Expr::Closure {
                                params: "move ||".to_string(),
                                body: Box::new(body),
                            }),
                        }],
                    )
                }
            }
            Widget::Toggle { label, on } => {
                let is_scheme_toggle = self.is_adaptive
                    && matches!(
                        node.events.get("on_change"),
                        Some(crate::description::EventAction::ToggleColorScheme)
                    );
                let label_expr = bound_str_ctx(node, "label", label, ctx);
                let prop_on = (!is_scheme_toggle)
                    .then(|| resolve_prop_param(node, "on", ctx).map(|(p, _)| p))
                    .flatten();
                let bound_on = (!is_scheme_toggle && prop_on.is_none())
                    .then(|| bound_expr(node, "on"))
                    .flatten();
                let (field_ref, owned_field) = if let Some(p) = prop_on {
                    (format!("&Signal::new({p})"), None)
                } else if let Some(expr) = bound_on {
                    (format!("&{expr}"), None)
                } else {
                    let field = self.claim(
                        node,
                        ctx,
                        "Signal<bool>",
                        &format!(
                            "Signal::new({})",
                            if is_scheme_toggle { false } else { *on }
                        ),
                    );
                    (format!("&{field}"), Some(field))
                };
                let mut e = Expr::call("toggle", vec![Expr::atom(field_ref), label_expr]);
                if let Some(a11y) = node.accessibility.effective_label() {
                    e = e.method("a11y_label", vec![string(a11y)]);
                }
                if disabled {
                    e = e.method("disabled", vec![Expr::atom("true")]);
                }
                if let Some(event) = wired.take("on_change") {
                    e = e.method("on_change", vec![handler(&event, "move |_|")]);
                }
                let built = e.method0("build");
                if is_scheme_toggle && let Some(field) = owned_field {
                    Expr::Block {
                        stmts: vec![
                            "let is_dark = preferences().color_scheme.is_dark();".to_string(),
                            format!(
                                "if {field}.get_untracked() != is_dark {{\n    {field}.set(is_dark);\n}}"
                            ),
                        ],
                        tail: Box::new(built),
                    }
                } else {
                    built
                }
            }
            Widget::RadioGroup { options, selected } => {
                let field = self.claim(
                    node,
                    ctx,
                    "Signal<usize>",
                    &format!("Signal::new({selected})"),
                );
                let mut e = Expr::call(
                    "radio_group",
                    vec![options_slice(options), Expr::atom(format!("&{field}"))],
                );
                if let Some(a11y) = node.accessibility.effective_label() {
                    e = e.method("label", vec![string(a11y)]);
                }
                if disabled {
                    e = e.method("disabled", vec![Expr::atom("true")]);
                }
                if let Some(event) = wired.take("on_change") {
                    e = e.method("on_change", vec![handler(&event, "move |_|")]);
                }
                e.method0("build")
            }
            Widget::SegmentedControl {
                options,
                selected,
                full_width,
                label,
                option_icons,
                icon_only,
            } => {
                let clamped = if options.is_empty() {
                    0
                } else {
                    (*selected).min(options.len() - 1)
                };
                let field = self.claim(
                    node,
                    ctx,
                    "Signal<usize>",
                    &format!("Signal::new({clamped})"),
                );
                let mut e = Expr::call(
                    "segmented_control",
                    vec![options_slice(options), Expr::atom(format!("&{field}"))],
                );
                if *full_width {
                    e = e.method("full_width", vec![Expr::atom("true")]);
                }
                let has_icons = option_icons
                    .iter()
                    .any(|o| o.as_deref().is_some_and(|s| !s.trim().is_empty()));
                if has_icons {
                    let icon_items: Vec<Expr> = (0..options.len())
                        .map(|i| {
                            match option_icons
                                .get(i)
                                .and_then(|o| o.as_deref())
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                            {
                                Some(name) => {
                                    Expr::call("Some", vec![self.lower_icon_source(name)])
                                }
                                None => Expr::atom("None"),
                            }
                        })
                        .collect();
                    e = e.method("icons", vec![Expr::Vector(icon_items)]);
                }
                if *icon_only {
                    e = e.method("icon_only", vec![Expr::atom("true")]);
                }
                if let Some(lbl) = node
                    .accessibility
                    .effective_label()
                    .or_else(|| label.as_deref().map(str::trim).filter(|s| !s.is_empty()))
                {
                    e = e.method("label", vec![string(lbl)]);
                }
                if disabled {
                    e = e.method("disabled", vec![Expr::atom("true")]);
                }
                if let Some(event) = wired.take("on_change") {
                    e = e.method("on_change", vec![handler(&event, "move |_|")]);
                }
                e.method0("build")
            }
            Widget::Slider {
                min,
                max,
                value,
                step,
            } => {
                let field_ref = if let Some((p, _)) = resolve_prop_param(node, "value", ctx) {
                    format!("&Signal::new({p})")
                } else if let Some(expr) = bound_expr(node, "value") {
                    format!("&{expr}")
                } else {
                    let field = self.claim(
                        node,
                        ctx,
                        "Signal<f32>",
                        &format!("Signal::new({})", float(*value)),
                    );
                    format!("&{field}")
                };
                let mut e = Expr::call("slider", vec![Expr::atom(field_ref)]).method(
                    "range",
                    vec![
                        bound_val_ctx(node, "min", num(*min), ctx),
                        bound_val_ctx(node, "max", num(*max), ctx),
                    ],
                );
                if let Some(s_expr) = bound_opt_val_ctx(node, "step", step.map(num), ctx) {
                    e = e.method("step", vec![s_expr]);
                }
                if let Some(a11y) = node.accessibility.effective_label() {
                    e = e.method("label", vec![string(a11y)]);
                }
                if disabled {
                    e = e.method("disabled", vec![Expr::atom("true")]);
                }
                if let Some(event) = wired.take("on_change") {
                    e = e.method("on_change", vec![handler(&event, "move |_|")]);
                }
                e.method0("build")
            }
            Widget::TextInput {
                placeholder,
                value,
                spellcheck,
                password,
                reveal_toggle,
                clearable,
                leading_icon,
            } => {
                let field = if let Some((p, _)) = resolve_prop_param(node, "value", ctx) {
                    format!("TextFieldState::new({p})")
                } else if let Some(expr) = bound_expr(node, "value") {
                    expr.to_string()
                } else {
                    self.claim(
                        node,
                        ctx,
                        "TextFieldState",
                        &format!("TextFieldState::new(\"{}\")", escape_str(value)),
                    )
                };
                let mut e = Expr::call("text_input", vec![Expr::atom(format!("&{field}"))]);
                if let Some(ph) = bound_opt_str_ctx(
                    node,
                    "placeholder",
                    (!placeholder.is_empty()).then_some(placeholder.as_str()),
                    ctx,
                ) {
                    e = e.method("placeholder", vec![ph]);
                }
                if let Some(a11y) = node.accessibility.effective_label() {
                    e = e.method("label", vec![string(a11y)]);
                }
                if *password {
                    e = e.method(
                        "content_type",
                        vec![Expr::atom(
                            "lumina::ImeContentType::new(lumina::ImeContentKind::Password)",
                        )],
                    );
                    if *reveal_toggle {
                        let rev_field = self.claim_named(
                            node,
                            ctx,
                            "reveal",
                            "Signal<bool>",
                            "Signal::new(false)",
                        );
                        e = e
                            .method("reveal", vec![Expr::atom(format!("{rev_field}.get()"))])
                            .method(
                                "trailing_icon",
                                vec![Expr::atom(format!(
                                    "if {rev_field}.get() {{ lumina_ui::icons::WidgetIcons::pick_or(|i| i.eye_off, '\u{2022}') }} else {{ lumina_ui::icons::WidgetIcons::pick_or(|i| i.eye, '\u{2022}') }}"
                                ))],
                            )
                            .method(
                                "on_trailing_icon",
                                vec![
                                    Expr::atom(format!(
                                        "if {rev_field}.get() {{ \"Hide password\" }} else {{ \"Show password\" }}"
                                    )),
                                    Expr::atom(format!(
                                        "{{ let sig = {rev_field}.clone(); move || sig.set(!sig.get_untracked()) }}"
                                    )),
                                ],
                            );
                    }
                }
                if *clearable {
                    e = e.method("clearable", vec![Expr::atom("true")]);
                }
                if let Some(name) = leading_icon
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    let src = self.lower_icon_source(name);
                    e = e.method("leading_icon", vec![src]);
                }
                if style.monospace == Some(true) {
                    e = e.method0("monospace");
                }
                if let Some(vars_expr) = style
                    .font_variations
                    .as_ref()
                    .and_then(font_variations_expr)
                {
                    e = e.method("font_variations", vec![vars_expr]);
                }
                if *spellcheck {
                    e = e.method("spellcheck", vec![Expr::atom("true")]);
                }
                if disabled {
                    e = e.method("disabled", vec![Expr::atom("true")]);
                }
                let on_change = wired.take("on_change");
                if node.has_validation() {
                    e = self.attach_validation(
                        e,
                        node,
                        ctx,
                        &field,
                        ValidatedInputKind::Text {
                            field_path: field.clone(),
                        },
                        on_change,
                        "move |v|",
                    );
                } else if let Some(event) = on_change {
                    e = e.method("on_change", vec![handler(&event, "move |_|")]);
                }
                if let Some(event) = wired.take("on_submit") {
                    e = e.method("on_submit", vec![handler(&event, "move |_|")]);
                }
                e.method0("build")
            }
            Widget::TextArea {
                placeholder,
                value,
                rows,
                spellcheck,
            } => {
                let field = if let Some((p, _)) = resolve_prop_param(node, "value", ctx) {
                    format!("TextFieldState::new({p})")
                } else if let Some(expr) = bound_expr(node, "value") {
                    expr.to_string()
                } else {
                    self.claim(
                        node,
                        ctx,
                        "TextFieldState",
                        &format!("TextFieldState::new(\"{}\")", escape_str(value)),
                    )
                };
                let mut e = Expr::call("text_area", vec![Expr::atom(format!("&{field}"))]);
                if let Some(ph) = bound_opt_str_ctx(
                    node,
                    "placeholder",
                    (!placeholder.is_empty()).then_some(placeholder.as_str()),
                    ctx,
                ) {
                    e = e.method("placeholder", vec![ph]);
                }
                if let Some(a11y) = node.accessibility.effective_label() {
                    e = e.method("label", vec![string(a11y)]);
                }
                if let Some(r) = rows {
                    e = e.method("rows", vec![Expr::atom(r.to_string())]);
                }
                if style.monospace == Some(true) {
                    e = e.method0("monospace");
                }
                if let Some(vars_expr) = style
                    .font_variations
                    .as_ref()
                    .and_then(font_variations_expr)
                {
                    e = e.method("font_variations", vec![vars_expr]);
                }
                if *spellcheck {
                    e = e.method("spellcheck", vec![Expr::atom("true")]);
                }
                if disabled {
                    e = e.method("disabled", vec![Expr::atom("true")]);
                }
                let on_change = wired.take("on_change");
                if node.has_validation() {
                    e = self.attach_validation(
                        e,
                        node,
                        ctx,
                        &field,
                        ValidatedInputKind::Text {
                            field_path: field.clone(),
                        },
                        on_change,
                        "move |v|",
                    );
                } else if let Some(event) = on_change {
                    e = e.method("on_change", vec![handler(&event, "move |_|")]);
                }
                e.method0("build")
            }
            Widget::NumberInput {
                value,
                min,
                max,
                step,
                precision,
            } => {
                let field = if let Some((p, _)) = resolve_prop_param(node, "value", ctx) {
                    format!("NumberInputState::new({p})")
                } else if let Some(expr) = bound_expr(node, "value") {
                    expr.to_string()
                } else {
                    self.claim(
                        node,
                        ctx,
                        "NumberInputState",
                        &format!("NumberInputState::new({})", float(*value)),
                    )
                };
                let mut e = Expr::call("number_input", vec![Expr::atom(format!("&{field}"))]);
                if let Some(a11y) = node.accessibility.effective_label() {
                    e = e.method("label", vec![string(a11y)]);
                }
                if let (Some(lo), Some(hi)) = (
                    bound_opt_val_ctx(node, "min", min.map(num), ctx),
                    bound_opt_val_ctx(node, "max", max.map(num), ctx),
                ) {
                    e = e.method("range", vec![lo, hi]);
                }
                if let Some(s) = bound_opt_val_ctx(node, "step", step.map(num), ctx) {
                    e = e.method("step", vec![s]);
                }
                if let Some(p) = precision {
                    e = e.method("precision", vec![Expr::atom(p.to_string())]);
                }
                if disabled {
                    e = e.method("disabled", vec![Expr::atom("true")]);
                }
                let on_change = wired.take("on_change");
                if node.has_validation() {
                    e = self.attach_validation(
                        e,
                        node,
                        ctx,
                        &field,
                        ValidatedInputKind::Number {
                            field_path: field.clone(),
                        },
                        on_change,
                        "move |v|",
                    );
                } else if let Some(event) = on_change {
                    e = e.method("on_change", vec![handler(&event, "move |_|")]);
                }
                e.method0("build")
            }
            Widget::ColorPicker => {
                // The description carries no colour, so the picker opens on
                // white until the format grows one (design §8).
                let field = self.claim(
                    node,
                    ctx,
                    "Signal<Hsv>",
                    "Signal::new(Hsv::new(0.0, 0.0, 1.0))",
                );
                Expr::call("color_picker", vec![Expr::atom(format!("&{field}"))]).method0("build")
            }
            Widget::DatePicker {
                value,
                placeholder,
                editable,
                clearable,
                show_today,
                monday_first,
                calendar_system,
                min_date,
                max_date,
            } => {
                let field = if let Some((p, _)) = resolve_prop_param(node, "value", ctx) {
                    format!("DatePickerState::new(CivilDate::parse_flexible(&{p}))")
                } else if let Some(expr) = bound_expr(node, "value") {
                    expr.to_string()
                } else {
                    let seed = match crate::widget_render::parse_optional_date(value.as_deref()) {
                        Some(d) => format!(
                            "DatePickerState::new(CivilDate::new({}, {}, {}))",
                            d.year(),
                            d.month(),
                            d.day()
                        ),
                        None => "DatePickerState::new(None)".to_string(),
                    };
                    self.claim(node, ctx, "DatePickerState", &seed)
                };
                let mut e = Expr::call("date_picker", vec![Expr::atom(format!("&{field}"))]);
                if let Some(a11y) = node.accessibility.effective_label() {
                    e = e.method("label", vec![string(a11y)]);
                }
                if let Some(ph) = bound_opt_str_ctx(
                    node,
                    "placeholder",
                    (!placeholder.is_empty()).then_some(placeholder.as_str()),
                    ctx,
                ) {
                    e = e.method("placeholder", vec![ph]);
                }
                if !*editable {
                    e = e.method("editable", vec![Expr::atom("false")]);
                }
                if *clearable {
                    e = e.method("clearable", vec![Expr::atom("true")]);
                }
                if !*show_today {
                    e = e.method("show_today", vec![Expr::atom("false")]);
                }
                if *monday_first {
                    e = e.method("week_start", vec![Expr::atom("Weekday::Monday")]);
                }
                if let Some(cal) = calendar_system {
                    e = e.method("calendar_system", vec![Expr::atom(cal.rust_expr())]);
                }
                if let Some(d) = crate::widget_render::parse_optional_date(min_date.as_deref()) {
                    e = e.method(
                        "min_date",
                        vec![Expr::atom(format!(
                            "CivilDate::new({}, {}, {}).expect(\"valid date\")",
                            d.year(),
                            d.month(),
                            d.day()
                        ))],
                    );
                }
                if let Some(d) = crate::widget_render::parse_optional_date(max_date.as_deref()) {
                    e = e.method(
                        "max_date",
                        vec![Expr::atom(format!(
                            "CivilDate::new({}, {}, {}).expect(\"valid date\")",
                            d.year(),
                            d.month(),
                            d.day()
                        ))],
                    );
                }
                if disabled {
                    e = e.method("disabled", vec![Expr::atom("true")]);
                }
                let on_change = wired.take("on_change");
                if node.has_validation() {
                    e = self.attach_validation(
                        e,
                        node,
                        ctx,
                        &field,
                        ValidatedInputKind::Date {
                            field_path: field.clone(),
                        },
                        on_change,
                        "move |v|",
                    );
                } else if let Some(event) = on_change {
                    e = e.method("on_change", vec![handler(&event, "move |_|")]);
                }
                e.method0("build")
            }
            Widget::Calendar {
                value,
                range_mode,
                range_end,
                show_today,
                show_clear,
                monday_first,
                calendar_system,
                min_date,
                max_date,
            } => {
                let field = if let Some((p, _)) = resolve_prop_param(node, "value", ctx) {
                    if *range_mode {
                        format!("CalendarState::range(CivilDate::parse_flexible(&{p}), None)")
                    } else {
                        format!("CalendarState::new(CivilDate::parse_flexible(&{p}))")
                    }
                } else if let Some(expr) = bound_expr(node, "value") {
                    expr.to_string()
                } else {
                    let fmt_opt_date = |raw: Option<&str>| -> String {
                        match crate::widget_render::parse_optional_date(raw) {
                            Some(d) => {
                                format!("CivilDate::new({}, {}, {})", d.year(), d.month(), d.day())
                            }
                            None => "None".to_string(),
                        }
                    };
                    let seed = if *range_mode {
                        format!(
                            "CalendarState::range({}, {})",
                            fmt_opt_date(value.as_deref()),
                            fmt_opt_date(range_end.as_deref())
                        )
                    } else {
                        format!("CalendarState::new({})", fmt_opt_date(value.as_deref()))
                    };
                    self.claim(node, ctx, "CalendarState", &seed)
                };
                let mut e = Expr::call("calendar", vec![Expr::atom(format!("&{field}"))]);
                if let Some(a11y) = node.accessibility.effective_label() {
                    e = e.method("label", vec![string(a11y)]);
                }
                if *show_today {
                    e = e.method("show_today", vec![Expr::atom("true")]);
                }
                if *show_clear {
                    e = e.method("show_clear", vec![Expr::atom("true")]);
                }
                if *monday_first {
                    e = e.method("week_start", vec![Expr::atom("Weekday::Monday")]);
                }
                if let Some(cal) = calendar_system {
                    e = e.method("calendar_system", vec![Expr::atom(cal.rust_expr())]);
                }
                if let Some(d) = crate::widget_render::parse_optional_date(min_date.as_deref()) {
                    e = e.method(
                        "min_date",
                        vec![Expr::atom(format!(
                            "CivilDate::new({}, {}, {}).expect(\"valid date\")",
                            d.year(),
                            d.month(),
                            d.day()
                        ))],
                    );
                }
                if let Some(d) = crate::widget_render::parse_optional_date(max_date.as_deref()) {
                    e = e.method(
                        "max_date",
                        vec![Expr::atom(format!(
                            "CivilDate::new({}, {}, {}).expect(\"valid date\")",
                            d.year(),
                            d.month(),
                            d.day()
                        ))],
                    );
                }
                if disabled {
                    e = e.method("disabled", vec![Expr::atom("true")]);
                }
                if let Some(event) = wired.take("on_change") {
                    e = e.method("on_change", vec![handler(&event, "move |_|")]);
                }
                if let Some(event) = wired.take("on_range_change") {
                    e = e.method("on_range_change", vec![handler(&event, "move |_|")]);
                }
                e.method0("build")
            }
            Widget::Select {
                options,
                selected,
                placeholder,
            } => {
                let seed = match selected {
                    Some(i) => format!("Signal::new(Some({i}))"),
                    None => "Signal::new(None)".to_string(),
                };
                let field = self.claim(node, ctx, "Signal<Option<usize>>", &seed);
                let open =
                    self.claim_named(node, ctx, "open", "Signal<bool>", "Signal::new(false)");
                let mut e = Expr::call(
                    "select",
                    vec![
                        options_slice(options),
                        Expr::atom(format!("&{field}")),
                        Expr::atom(format!("&{open}")),
                    ],
                );
                if let Some(ph) = bound_opt_str_ctx(
                    node,
                    "placeholder",
                    (!placeholder.is_empty()).then_some(placeholder.as_str()),
                    ctx,
                ) {
                    e = e.method("placeholder", vec![ph]);
                }
                if let Some(a11y) = node.accessibility.effective_label() {
                    e = e.method("label", vec![string(a11y)]);
                }
                if style.monospace == Some(true) {
                    e = e.method0("monospace");
                }
                if disabled {
                    e = e.method("disabled", vec![Expr::atom("true")]);
                }
                let on_change = wired.take("on_change");
                if node.has_validation() {
                    e = self.attach_validation(
                        e,
                        node,
                        ctx,
                        &field,
                        ValidatedInputKind::Select {
                            field_path: field.clone(),
                            options: options.clone(),
                        },
                        on_change,
                        "move |_, v|",
                    );
                } else if let Some(event) = on_change {
                    e = e.method("on_change", vec![handler(&event, "move |_, _|")]);
                }
                e.method0("build")
            }
            Widget::Combobox {
                options,
                selected,
                placeholder,
                allow_custom,
                clearable,
                multiple,
                selected_indices,
                chip_wrap,
                max_visible_chips,
            } => {
                if *multiple {
                    let seed = if selected_indices.is_empty() {
                        "MultiComboboxState::default()".to_string()
                    } else {
                        let list = selected_indices
                            .iter()
                            .map(usize::to_string)
                            .collect::<Vec<_>>()
                            .join(", ");
                        format!("MultiComboboxState::new([{list}])")
                    };
                    let field = self.claim(node, ctx, "MultiComboboxState", &seed);
                    let mut e = Expr::call(
                        "multi_combobox",
                        vec![options_slice(options), Expr::atom(format!("&{field}"))],
                    );
                    if let Some(a11y) = node.accessibility.effective_label() {
                        e = e.method("label", vec![string(a11y)]);
                    }
                    if let Some(ph) = bound_opt_str_ctx(
                        node,
                        "placeholder",
                        (!placeholder.is_empty()).then_some(placeholder.as_str()),
                        ctx,
                    ) {
                        e = e.method("placeholder", vec![ph]);
                    }
                    if *chip_wrap {
                        e = e.method("chip_mode", vec![Expr::atom("MultiComboboxChipMode::Wrap")]);
                    }
                    if let Some(max_chips) = *max_visible_chips {
                        e = e.method(
                            "max_visible_chips",
                            vec![Expr::atom(format!("Some({max_chips})"))],
                        );
                    }
                    if *allow_custom {
                        e = e.method("allow_custom", vec![Expr::atom("true")]);
                    }
                    if !*clearable {
                        e = e.method("clearable", vec![Expr::atom("false")]);
                    }
                    if disabled {
                        e = e.method("disabled", vec![Expr::atom("true")]);
                    }
                    let on_change = wired.take("on_change");
                    if node.has_validation() {
                        e = self.attach_validation(
                            e,
                            node,
                            ctx,
                            &field,
                            ValidatedInputKind::MultiCombobox {
                                field_path: field.clone(),
                            },
                            on_change,
                            "move |_, v|",
                        );
                    } else if let Some(event) = on_change {
                        e = e.method("on_change", vec![handler(&event, "move |_, _|")]);
                    }
                    if let Some(event) = wired.take("on_query_change") {
                        e = e.method("on_query_change", vec![handler(&event, "move |_|")]);
                    }
                    e.method0("build")
                } else {
                    let seed = match selected {
                        Some(i) => format!("ComboboxState::new(Some({i}))"),
                        None => "ComboboxState::new(None)".to_string(),
                    };
                    let field = self.claim(node, ctx, "ComboboxState", &seed);
                    let mut e = Expr::call(
                        "combobox",
                        vec![options_slice(options), Expr::atom(format!("&{field}"))],
                    );
                    if let Some(a11y) = node.accessibility.effective_label() {
                        e = e.method("label", vec![string(a11y)]);
                    }
                    if let Some(ph) = bound_opt_str_ctx(
                        node,
                        "placeholder",
                        (!placeholder.is_empty()).then_some(placeholder.as_str()),
                        ctx,
                    ) {
                        e = e.method("placeholder", vec![ph]);
                    }
                    if *allow_custom {
                        e = e.method("allow_custom", vec![Expr::atom("true")]);
                    }
                    if *clearable {
                        e = e.method("clearable", vec![Expr::atom("true")]);
                    }
                    if disabled {
                        e = e.method("disabled", vec![Expr::atom("true")]);
                    }
                    let on_change = wired.take("on_change");
                    if node.has_validation() {
                        e = self.attach_validation(
                            e,
                            node,
                            ctx,
                            &field,
                            ValidatedInputKind::Combobox {
                                field_path: field.clone(),
                            },
                            on_change,
                            "move |_, v|",
                        );
                    } else if let Some(event) = on_change {
                        e = e.method("on_change", vec![handler(&event, "move |_, _|")]);
                    }
                    if let Some(event) = wired.take("on_query_change") {
                        e = e.method("on_query_change", vec![handler(&event, "move |_|")]);
                    }
                    e.method0("build")
                }
            }

            // ── Display ─────────────────────────────────────────────────
            Widget::Label { text } => {
                let mut e = Expr::call("label", vec![bound_str_ctx(node, "text", text, ctx)]);
                if let Some(tier) = style.text_tier {
                    e = e.method("tier", vec![Expr::atom(text_tier(tier))]);
                }
                if let Some(size) = style.font_size {
                    e = e.method("font_size", vec![num(size)]);
                }
                if matches!(style.font_weight, Some(FontWeight::Bold)) {
                    e = e.method("weight", vec![Expr::atom("FontWeight::Bold")]);
                }
                if let Some(ls) = style.letter_spacing {
                    e = e.method("letter_spacing", vec![num(ls)]);
                }
                if style.monospace == Some(true) {
                    e = e.method0("monospace");
                }
                if style.tabular_nums == Some(true) {
                    e = e.method0("tabular_nums");
                }
                if let Some(vars_expr) = style
                    .font_variations
                    .as_ref()
                    .and_then(font_variations_expr)
                {
                    e = e.method("font_variations", vec![vars_expr]);
                }
                if let Some(color) =
                    self.bound_color_expr(node, "style.text_color", style.text_color.as_ref(), ctx)
                {
                    e = e.method("color", vec![color]);
                }
                e.method0("build")
            }
            Widget::Image {
                source,
                fit,
                alt,
                tint,
                corner_radius,
                playing,
                loop_mode,
            } => {
                if let Some((img_param, _)) = resolve_prop_param(node, "source", ctx) {
                    self.placeholders = true;
                    Expr::call0("panel").method(
                        "build",
                        vec![Expr::Vector(vec![
                            Expr::call("label", vec![Expr::atom(img_param)]).method0("build"),
                        ])],
                    )
                } else if let Some((const_name, is_svg)) = self.claim_image_asset(source) {
                    let tint_expr = self.color_expr(tint.as_ref(), ctx);
                    if tint_expr.is_some() {
                        self.needs_tint_helper = true;
                    }
                    if is_svg {
                        let mut e = Expr::call0("View::new")
                            .method(
                                "svg_image",
                                vec![Expr::atom(const_name), Expr::atom("false")],
                            )
                            .method("image_fit", vec![Expr::atom(image_fit_expr(*fit))])
                            .method("role", vec![Expr::atom("Role::Image")]);
                        if !alt.is_empty() {
                            e = e.method("label", vec![string(alt)]);
                        }
                        if corner_radius.is_some() || tint_expr.is_some() {
                            let mut s = Expr::atom("s");
                            if let Some(r) = corner_radius {
                                s = s.method("corner_radius", vec![Expr::atom(self.radius(*r))]);
                            }
                            if let Some(t) = tint_expr {
                                s = s.method("filter", vec![Expr::call("tint_filter", vec![t])]);
                            }
                            e = e.method(
                                "with_style",
                                vec![Expr::Closure {
                                    params: "|s|".to_string(),
                                    body: Box::new(s),
                                }],
                            );
                        }
                        e
                    } else {
                        let mut e = Expr::call("image_bytes", vec![Expr::atom(const_name)]);
                        if let Some(f) = fit {
                            e = e.method("fit", vec![Expr::atom(image_fit_expr(Some(*f)))]);
                        }
                        if !alt.is_empty() {
                            e = e.method("alt", vec![string(alt)]);
                        }
                        if let Some(r) = corner_radius {
                            e = e.method("corner_radius", vec![Expr::atom(self.radius(*r))]);
                        }
                        if let Some(playing_expr) = bound_opt_val_ctx(
                            node,
                            "playing",
                            (!*playing).then(|| Expr::atom("false")),
                            ctx,
                        ) {
                            e = e.method("playing", vec![playing_expr]);
                        }
                        if let Some(mode) = loop_mode {
                            e = e
                                .method("loop_mode", vec![Expr::atom(image_loop_mode_expr(*mode))]);
                        }
                        e = e.method0("build");
                        if let Some(t) = tint_expr {
                            e = e.method(
                                "with_style",
                                vec![Expr::Closure {
                                    params: "|s|".to_string(),
                                    body: Box::new(Expr::atom("s").method(
                                        "filter",
                                        vec![Expr::call("tint_filter", vec![t])],
                                    )),
                                }],
                            );
                        }
                        e
                    }
                } else {
                    self.placeholders = true;
                    let detail = if alt.is_empty() { source } else { alt };
                    not_yet_exportable("Image", detail)
                }
            }
            Widget::Icon { name, size, color } => {
                let src = self.bound_icon_source(node, "name", name, ctx);
                let mut e = Expr::call("icon", vec![src]);
                if let Some(sz) = bound_opt_val_ctx(node, "size", size.map(num), ctx) {
                    e = e.method("size", vec![sz]);
                }
                if let Some(c) = self.bound_color_expr(node, "color", color.as_ref(), ctx) {
                    e = e.method("color", vec![c]);
                }
                e.method0("build")
            }
            Widget::Tabs { labels, active } => {
                let field = self.claim(
                    node,
                    ctx,
                    "Signal<usize>",
                    &format!("Signal::new({active})"),
                );
                let mut e = Expr::call(
                    "tabs",
                    vec![options_slice(labels), Expr::atom(format!("&{field}"))],
                );
                if let Some(a11y) = node.accessibility.effective_label() {
                    e = e.method("label", vec![string(a11y)]);
                }
                if disabled {
                    e = e.method("disabled", vec![Expr::atom("true")]);
                }
                if let Some(event) = wired.take("on_change") {
                    e = e.method("on_tab_change", vec![handler(&event, "move |_|")]);
                }
                e.method0("build")
            }
            Widget::ProgressBar {
                value,
                label,
                indeterminate,
            } => {
                let mut e = Expr::call(
                    "progress_bar",
                    vec![bound_val_ctx(node, "value", num(*value), ctx)],
                );
                if *indeterminate {
                    e = e.method("indeterminate", vec![Expr::atom("true")]);
                }
                if let Some(text) = bound_opt_str_ctx(node, "label", label.as_deref(), ctx) {
                    e = e.method("label", vec![text]);
                }
                e.method0("build")
            }
            Widget::Badge { text, variant } => {
                let e = Expr::call("badge", vec![bound_str_ctx(node, "text", text, ctx)])
                    .method("variant", vec![Expr::atom(badge_variant(*variant))]);
                control_typography(e, style).method0("build")
            }
            Widget::Chip { text, selected } => {
                let mut e = Expr::call("chip", vec![bound_str_ctx(node, "text", text, ctx)])
                    .method(
                        "selected",
                        vec![bound_val_ctx(
                            node,
                            "selected",
                            Expr::atom(selected.to_string()),
                            ctx,
                        )],
                    );
                e = control_typography(e, style);
                if let Some(event) = wired.take("on_click") {
                    e = e.method("on_click", vec![handler(&event, "move ||")]);
                }
                e.method0("build")
            }

            // ── Data ────────────────────────────────────────────────────
            Widget::Table {
                columns,
                row_count,
                striped,
            } => {
                let mut e = Expr::call(
                    "table",
                    vec![
                        Expr::Slice(columns.iter().map(table_column).collect()),
                        Expr::atom(format!("&(0..{row_count}).collect::<Vec<usize>>()")),
                        Expr::Closure {
                            params: "|_row, _col, _selected|".to_string(),
                            body: Box::new(
                                Expr::call("label", vec![Expr::atom("\"\\u{2014}\"")])
                                    .method0("build"),
                            ),
                        },
                    ],
                );
                if *striped {
                    e = e.method("striped", vec![Expr::atom("true")]);
                }
                if let Some(event) = wired.take("on_select") {
                    e = e.method("on_activate", vec![handler(&event, "move |_|")]);
                }
                e.method0("build")
            }
            Widget::TreeView { items, item_icons } => {
                let has_icons = item_icons
                    .iter()
                    .any(|o| o.as_deref().is_some_and(|s| !s.trim().is_empty()));
                let mut e = if has_icons {
                    let nodes: Vec<Expr> = items
                        .iter()
                        .enumerate()
                        .map(|(i, item)| {
                            let icon_expr = match item_icons
                                .get(i)
                                .and_then(|o| o.as_deref())
                                .filter(|s| !s.trim().is_empty())
                            {
                                Some(name) => {
                                    let src = self.lower_icon_source(name);
                                    Expr::call("Some", vec![src])
                                }
                                None => Expr::atom("None"),
                            };
                            Expr::call(
                                "TreeNode::leaf",
                                vec![
                                    Expr::atom(i.to_string()),
                                    Expr::call("", vec![owned_string(item), icon_expr]),
                                ],
                            )
                        })
                        .collect();
                    Expr::call(
                        "tree_view",
                        vec![
                            Expr::Slice(nodes),
                            Expr::Closure {
                                params: "|data, _depth, _selected|".to_string(),
                                body: Box::new(Expr::atom(
                                    "if let Some(src) = data.1 { hstack([icon(src).size(14.0).build(), label(data.0.as_str()).build()]).gap(Space::Xs).build() } else { label(data.0.as_str()).build() }",
                                )),
                            },
                        ],
                    )
                } else {
                    Expr::call(
                        "tree_view",
                        vec![
                            Expr::Slice(
                                items
                                    .iter()
                                    .enumerate()
                                    .map(|(i, item)| {
                                        Expr::call(
                                            "TreeNode::leaf",
                                            vec![Expr::atom(i.to_string()), owned_string(item)],
                                        )
                                    })
                                    .collect(),
                            ),
                            Expr::Closure {
                                params: "|data, _depth, _selected|".to_string(),
                                body: Box::new(
                                    Expr::call("label", vec![Expr::atom("data.as_str()")])
                                        .method0("build"),
                                ),
                            },
                        ],
                    )
                };
                if let Some(event) = wired.take("on_select") {
                    e = e.method("on_select", vec![handler(&event, "move |_|")]);
                }
                e.method0("build")
            }
            Widget::ListView { items } => {
                let field = self.claim(node, ctx, "ListState", "ListState::new()");
                let mut e = Expr::call(
                    "list_view",
                    vec![
                        Expr::atom(format!("&{field}")),
                        Expr::Vector(
                            items
                                .iter()
                                .enumerate()
                                .map(|(i, item)| {
                                    Expr::call(
                                        "ListItem::new",
                                        vec![Expr::atom(i.to_string()), owned_string(item)],
                                    )
                                })
                                .collect(),
                        ),
                        Expr::Closure {
                            params: "|data, _selected|".to_string(),
                            body: Box::new(
                                Expr::call("label", vec![Expr::atom("data.as_str()")])
                                    .method0("build"),
                            ),
                        },
                    ],
                );
                if let Some(event) = wired.take("on_select") {
                    e = e.method("on_activate", vec![handler(&event, "move |_|")]);
                }
                e.method0("build")
            }

            // ── Navigation ──────────────────────────────────────────────
            Widget::Breadcrumb {
                segments,
                separator,
            } => {
                let mut e = Expr::call("breadcrumb", vec![options_slice(segments)]);
                if let Some(sep) = separator {
                    e = e.method("separator", vec![string(sep)]);
                }
                if let Some(event) = wired.take("on_navigate") {
                    e = e.method("on_navigate", vec![handler(&event, "move |_|")]);
                }
                e.method0("build")
            }
            Widget::MenuBar { labels } => Expr::call(
                "menu_bar",
                vec![Expr::Vector(
                    labels
                        .iter()
                        .map(|l| {
                            Expr::call("menu_bar_item", vec![string(l), Expr::Vector(Vec::new())])
                        })
                        .collect(),
                )],
            )
            .method0("build"),

            // ── Feedback ────────────────────────────────────────────────
            Widget::Spinner { size, label } => {
                let mut e = Expr::call0("spinner");
                if let Some(s) = bound_opt_val_ctx(node, "size", size.map(num), ctx) {
                    e = e.method("size", vec![s]);
                }
                if let Some(text) = bound_opt_str_ctx(node, "label", label.as_deref(), ctx) {
                    e = e.method("label", vec![text]);
                }
                e.method0("build")
            }
            Widget::Alert {
                message,
                title,
                variant,
            } => {
                let mut e = if let Some(t) = bound_opt_str_ctx(
                    node,
                    "title",
                    title.as_deref().map(str::trim).filter(|s| !s.is_empty()),
                    ctx,
                ) {
                    Expr::call("alert", vec![t])
                        .method("detail", vec![bound_str_ctx(node, "message", message, ctx)])
                } else {
                    Expr::call("alert", vec![bound_str_ctx(node, "message", message, ctx)])
                };
                if !matches!(variant, crate::description::AlertVariant::Info) {
                    e = e.method("variant", vec![Expr::atom(variant.rust_expr())]);
                }
                e.method0("build")
            }
            Widget::EmptyState {
                title,
                description,
                icon,
                action_label,
            } => {
                let mut e = Expr::call(
                    "empty_state",
                    vec![bound_str_ctx(node, "title", title, ctx)],
                );
                if let Some(desc) = bound_opt_str_ctx(
                    node,
                    "description",
                    description
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty()),
                    ctx,
                ) {
                    e = e.method("description", vec![desc]);
                }
                if let Some(name) = icon.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                    let src = self.lower_icon_source(name);
                    e = e.method("icon", vec![src]);
                }
                if let Some(lbl) = bound_opt_str_ctx(
                    node,
                    "action_label",
                    action_label
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty()),
                    ctx,
                ) {
                    let cb = if let Some(event) = wired.take("on_click") {
                        handler(&event, "move ||")
                    } else {
                        Expr::atom("|| {}")
                    };
                    e = e.method("action", vec![lbl, cb]);
                }
                e.method0("build")
            }
            Widget::ErrorState {
                title,
                description,
                retry_label,
            } => {
                let mut e = Expr::call(
                    "error_state",
                    vec![bound_str_ctx(node, "title", title, ctx)],
                );
                if let Some(desc) = bound_opt_str_ctx(
                    node,
                    "description",
                    description
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty()),
                    ctx,
                ) {
                    e = e.method("description", vec![desc]);
                }
                if let Some(lbl) = bound_opt_str_ctx(
                    node,
                    "retry_label",
                    retry_label
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty()),
                    ctx,
                ) {
                    let cb = if let Some(event) = wired.take("on_click") {
                        handler(&event, "move ||")
                    } else {
                        Expr::atom("|| {}")
                    };
                    e = e.method("retry", vec![lbl, cb]);
                }
                e.method0("build")
            }
            Widget::Skeleton { lines, shape } => match shape {
                crate::description::SkeletonShape::Lines => Expr::call0("skeleton")
                    .method("lines", vec![Expr::atom((*lines).clamp(1, 12).to_string())])
                    .method0("build"),
                crate::description::SkeletonShape::Block => {
                    Expr::call("skeleton_block", vec![num(200.0), num(96.0)])
                }
                crate::description::SkeletonShape::Circle => {
                    Expr::call("skeleton_circle", vec![num(48.0)])
                }
            },

            // ── Compound ────────────────────────────────────────────────
            Widget::RichLabel { text } => {
                let mut e = Expr::call(
                    "rich_label",
                    vec![
                        Expr::call0("RichText::new")
                            .method("text", vec![bound_str_ctx(node, "text", text, ctx)]),
                    ],
                );
                if let Some(tier) = style.text_tier {
                    e = e.method("tier", vec![Expr::atom(text_tier(tier))]);
                }
                if let Some(size) = style.font_size {
                    e = e.method("font_size", vec![num(size)]);
                }
                if let Some(ls) = style.letter_spacing {
                    e = e.method("letter_spacing", vec![num(ls)]);
                }
                if style.monospace == Some(true) {
                    e = e.method0("monospace");
                }
                if style.tabular_nums == Some(true) {
                    e = e.method0("tabular_nums");
                }
                if let Some(vars_expr) = style
                    .font_variations
                    .as_ref()
                    .and_then(font_variations_expr)
                {
                    e = e.method("font_variations", vec![vars_expr]);
                }
                if let Some(color) =
                    self.bound_color_expr(node, "style.text_color", style.text_color.as_ref(), ctx)
                {
                    e = e.method("color", vec![color]);
                }
                e.method0("build")
            }
            Widget::IconButton { icon, label, size } => {
                let src = self.bound_icon_source(node, "icon", icon, ctx);
                let mut e = Expr::call(
                    "icon_button",
                    vec![src, bound_str_ctx(node, "label", label, ctx)],
                );
                if let Some(s) = bound_opt_val_ctx(node, "size", size.map(num), ctx) {
                    e = e.method("size", vec![s]);
                }
                if let Some(screen_var) = self.active_route_variant(node) {
                    ctx.uses_state = true;
                    e = e.method(
                        "active",
                        vec![Expr::atom(format!(
                            "matches!(state.nav.top(), Some(Screen::{screen_var}))"
                        ))],
                    );
                }
                if node.has_tooltip() {
                    e = e.method0("no_tooltip");
                }
                e = e.method0("build");
                match wired.take("on_click") {
                    Some(event) => e.method("on_click", vec![handler(&event, "move ||")]),
                    None => e,
                }
            }
            Widget::Menu { items, item_icons } => {
                let select = wired.take("on_select");
                let inline_sc = self.inline_shortcut_expr(node);
                let entries: Vec<Expr> = items
                    .iter()
                    .enumerate()
                    .map(|(i, item)| {
                        let mut entry = Expr::call("menu_item", vec![string(item)]);
                        if let Some(icon_name) = item_icons
                            .get(i)
                            .and_then(|o| o.as_deref())
                            .filter(|s| !s.trim().is_empty())
                        {
                            let src = self.lower_icon_source(icon_name);
                            entry = entry.method("icon", vec![src]);
                        }
                        if i == 0
                            && let Some(ref sc_expr) = inline_sc
                        {
                            entry = entry.method("shortcut", vec![Expr::atom(sc_expr.clone())]);
                        }
                        match &select {
                            Some(event) => entry
                                .method("action", vec![handler(event, "move ||")])
                                .method0("into"),
                            None => entry.method0("into"),
                        }
                    })
                    .collect();
                Expr::call("menu", vec![Expr::Vector(entries)]).method0("build")
            }

            // ── Chrome ──────────────────────────────────────────────────
            Widget::Toolbar => {
                let items_expr = match children {
                    ChildrenExpr::Static(list) => Expr::Vector(
                        list.into_iter()
                            .map(|c| Expr::call("ToolbarItem::custom", vec![c]))
                            .collect(),
                    ),
                    ChildrenExpr::Iter { toolbar_expr, .. } => toolbar_expr,
                    ChildrenExpr::Slot(var) => Expr::atom(format!(
                        "{var}.into_iter().map(ToolbarItem::custom).collect::<Vec<_>>()"
                    )),
                };
                Expr::call("toolbar", vec![items_expr]).method0("build")
            }
            Widget::StatusBar => Expr::call0("status_bar")
                .method("left", vec![children.into_vec_expr()])
                .method0("build"),

            // ── Custom (§1.12) ──────────────────────────────────────────
            Widget::Custom {
                type_name,
                properties,
            } => {
                if let Some(manifest) = self.custom_widgets.get(type_name) {
                    let args: Vec<Expr> = manifest
                        .constructor_args
                        .iter()
                        .map(|arg| {
                            let trimmed = arg.trim();
                            if trimmed.contains("state.")
                                || trimmed == "state"
                                || trimmed == "&state"
                            {
                                ctx.uses_state = true;
                            }
                            if ctx.state_is_owned && trimmed == "state" {
                                Expr::atom("&state")
                            } else {
                                Expr::atom(trimmed)
                            }
                        })
                        .collect();
                    let mut e = Expr::call(&manifest.constructor, args);
                    for (prop_key, prop_def) in &manifest.properties {
                        let val_expr = if let Some(expr) = bound_expr(node, prop_key) {
                            match prop_def {
                                crate::custom_widgets::CustomPropDef::String { .. } => {
                                    Expr::atom(format!("&{expr}"))
                                }
                                _ => Expr::atom(expr),
                            }
                        } else {
                            let stored = properties.get(prop_key);
                            match prop_def {
                                crate::custom_widgets::CustomPropDef::F32 { .. } => {
                                    num(prop_def.f32_value(stored))
                                }
                                crate::custom_widgets::CustomPropDef::Bool { .. } => {
                                    Expr::atom(prop_def.bool_value(stored).to_string())
                                }
                                crate::custom_widgets::CustomPropDef::String { .. } => {
                                    string(&prop_def.string_value(stored))
                                }
                                crate::custom_widgets::CustomPropDef::Enum {
                                    rust_type, ..
                                } => {
                                    let val = prop_def.string_value(stored);
                                    if let Some(ty) = rust_type
                                        .as_deref()
                                        .map(str::trim)
                                        .filter(|s| !s.is_empty())
                                    {
                                        let variant =
                                            crate::custom_widgets::enum_variant_ident(&val);
                                        Expr::atom(format!("{ty}::{variant}"))
                                    } else {
                                        string(&val)
                                    }
                                }
                            }
                        };
                        e = e.method(prop_key, vec![val_expr]);
                    }
                    e.method0("build")
                } else {
                    let fn_name = self.idents.slot_fn(type_name).unwrap_or("custom_slot");
                    ctx.uses_state = true;
                    Expr::call(
                        format!("crate::slots::{fn_name}"),
                        vec![Expr::atom(if ctx.state_is_owned {
                            "&state"
                        } else {
                            "state"
                        })],
                    )
                }
            }
        };
        Ok(expr)
    }

    /// `vstack`/`hstack` with either an explicit spacing token or designed gap.
    fn stack_with_token(
        &mut self,
        name: &str,
        gap: Option<f32>,
        gap_token: Option<&str>,
        children: Expr,
    ) -> Expr {
        let stack = Expr::call(name, vec![children]);
        if let Some(tok) = gap_token
            && let Some(expr) = self.space_token_expr(tok)
        {
            return stack.method("gap", vec![Expr::atom(expr)]).method0("build");
        }
        match gap {
            Some(g) => stack.method("gap", vec![Expr::atom(self.space(g))]),
            None => stack,
        }
        .method0("build")
    }

    /// The source for a gap: the named step that resolves to this measure
    /// under the project's theme, so a re-themed app keeps the designer's
    /// rhythm, and `Space::Px` only where the scale has no step for it.
    fn space(&self, px: f32) -> String {
        let tokens = self.theme.tokens();
        SPACE_STEPS
            .iter()
            .find(|(step, _)| (tokens.space(*step) - px).abs() < 0.01)
            .map(|(_, name)| (*name).to_string())
            .unwrap_or_else(|| format!("Space::Px({})", float(px)))
    }

    /// The source for a corner radius, matched to a named step the same way
    /// as [`space`](Self::space).
    fn radius(&self, px: f32) -> String {
        let tokens = self.theme.tokens();
        RADIUS_STEPS
            .iter()
            .find(|(step, _)| (tokens.radius(*step) - px).abs() < 0.01)
            .map(|(_, name)| (*name).to_string())
            .unwrap_or_else(|| format!("Radius::Px({})", float(px)))
    }

    /// Builds a self-managed `scroll_view(content)` expression with optional
    /// disambiguating `.key_prefix(...)` and inner content padding.
    fn build_scroll_view_expr(
        &mut self,
        content: Expr,
        style: &NodeStyle,
        key_prefix: Option<&str>,
    ) -> Expr {
        let mut sv = Expr::call("scroll_view", vec![content]);
        if let Some(prefix) = key_prefix {
            sv = sv.method("key_prefix", vec![string(prefix)]);
        }
        self.apply_scroll_content_padding(sv, style)
            .method0("build")
    }

    /// Attaches `.content_padding(...)` / `.content_padding_edges(...)` onto a
    /// `scroll_view(...)` builder expression so padding lives inside the scroll
    /// viewport rather than shrinking the outer wrapper clip rect.
    fn apply_scroll_content_padding(&mut self, expr: Expr, style: &NodeStyle) -> Expr {
        if let Some(ref tok) = style.tokens.padding
            && let Some(space_expr) = self.space_token_expr(tok)
        {
            return expr.method("content_padding", vec![Expr::atom(space_expr)]);
        }
        if let Some(edges) = &style.padding {
            let [top, right, bottom, left] = edges.to_array();
            if top == right && right == bottom && bottom == left {
                return expr.method("content_padding", vec![Expr::atom(self.space(top))]);
            }
            return expr.method(
                "content_padding_edges",
                vec![
                    Expr::atom(self.space(top)),
                    Expr::atom(self.space(right)),
                    Expr::atom(self.space(bottom)),
                    Expr::atom(self.space(left)),
                ],
            );
        }
        expr
    }

    /// Appends the padding statement(s) for four edges: one step when they agree,
    /// or logical inline/block setters when `self.logical_edges` is enabled.
    fn push_padding_stmts(&self, edges: &Edges, out: &mut Vec<String>) {
        let [top, right, bottom, left] = edges.to_array();
        if top == right && right == bottom && bottom == left {
            out.push(format!("s = s.padding({});", self.space(top)));
        } else if self.logical_edges {
            if top == bottom {
                out.push(format!("s = s.padding_block({});", self.space(top)));
            } else {
                out.push(format!("s = s.padding_top({});", self.space(top)));
                out.push(format!("s = s.padding_bottom({});", self.space(bottom)));
            }
            if left == right {
                out.push(format!("s = s.padding_inline({});", self.space(left)));
            } else {
                out.push(format!("s = s.padding_inline_start({});", self.space(left)));
                out.push(format!("s = s.padding_inline_end({});", self.space(right)));
            }
        } else {
            out.push(format!(
                "s = s.padding_edges({}, {}, {}, {});",
                self.space(top),
                self.space(right),
                self.space(bottom),
                self.space(left)
            ));
        }
    }

    /// Appends the margin statement(s) for four edges.
    fn push_margin_stmts(&self, edges: &Edges, out: &mut Vec<String>) {
        let [top, right, bottom, left] = edges.to_array();
        if top == right && right == bottom && bottom == left {
            out.push(format!("s = s.margin({});", float(top)));
        } else if self.logical_edges {
            if top == bottom {
                out.push(format!("s = s.margin_block({});", float(top)));
            } else {
                out.push(format!("s = s.margin_top({});", float(top)));
                out.push(format!("s = s.margin_bottom({});", float(bottom)));
            }
            if left == right {
                out.push(format!("s = s.margin_inline({});", float(left)));
            } else {
                out.push(format!("s = s.margin_inline_start({});", float(left)));
                out.push(format!("s = s.margin_inline_end({});", float(right)));
            }
        } else {
            out.push(margin_stmt(edges));
        }
    }

    /// Claims a `UiState` field for this node, returning the path to read it
    /// through (`state.ui.settings_volume`).
    fn claim(&mut self, node: &WidgetNode, ctx: &mut NodeContext, ty: &str, init: &str) -> String {
        self.claim_named(node, ctx, "", ty, init)
    }

    fn bound_color_expr(
        &mut self,
        node: &WidgetNode,
        key: &str,
        fallback: Option<&ColorValue>,
        ctx: &mut NodeContext,
    ) -> Option<Expr> {
        if let Some((param, ComponentPropKind::Color { .. })) = resolve_prop_param(node, key, ctx) {
            return Some(Expr::atom(param));
        }
        self.color_expr(fallback, ctx)
    }

    fn bound_color_source(
        &mut self,
        node: &WidgetNode,
        key: &str,
        fallback: Option<&ColorValue>,
        ctx: &mut NodeContext,
    ) -> Option<String> {
        if let Some((param, ComponentPropKind::Color { .. })) = resolve_prop_param(node, key, ctx) {
            return Some(param);
        }
        self.color_source(fallback, ctx)
    }

    fn bound_icon_source(
        &mut self,
        node: &WidgetNode,
        key: &str,
        fallback: &str,
        ctx: &mut NodeContext,
    ) -> Expr {
        if let Some((param, ComponentPropKind::Icon { .. })) = resolve_prop_param(node, key, ctx) {
            return Expr::atom(param);
        }
        self.lower_icon_source(fallback)
    }

    /// Claims a `UiState` (or component-local `<Name>State`) field, with `role`
    /// distinguishing a widget's second piece of state (a select's open flag).
    fn claim_named(
        &mut self,
        node: &WidgetNode,
        ctx: &mut NodeContext,
        role: &str,
        ty: &str,
        init: &str,
    ) -> String {
        let base = node
            .name
            .as_deref()
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| node.widget.type_name());
        if let Some(ref mut scope) = ctx.component {
            let stem = if role.is_empty() {
                base.to_string()
            } else {
                format!("{base} {role}")
            };
            let name = scope.comp_field_names.unique(&field_ident(&stem));
            scope.comp_fields.push(UiField {
                name: name.clone(),
                ty: ty.to_string(),
                init: init.to_string(),
            });
            return format!("comp_state.{name}");
        }
        let stem = if role.is_empty() {
            format!("{} {}", ctx.screen, base)
        } else {
            format!("{} {} {role}", ctx.screen, base)
        };
        let name = self.field_names.unique(&field_ident(&stem));
        self.fields.push(UiField {
            name: name.clone(),
            ty: ty.to_string(),
            init: init.to_string(),
        });
        ctx.uses_state = true;
        format!("state.ui.{name}")
    }

    /// The statements a node's [`NodeStyle`] contributes to its style closure,
    /// mirroring `canvas::apply_node_style` field for field. Fields left `None`
    /// contribute nothing, so the theme's defaults apply exactly as they do on
    /// the canvas.
    fn style_stmts(
        &mut self,
        style: &NodeStyle,
        base_style: Option<&NodeStyle>,
        node: &WidgetNode,
        ctx: &mut NodeContext,
    ) -> Vec<String> {
        let has_style_prop =
            ctx.component.is_some() && node.bindings.keys().any(|k| k.starts_with("style."));
        if style.is_empty() && !has_style_prop {
            return Vec::new();
        }
        let mut out = Vec::new();
        for (field, value) in [
            ("width", style.width),
            ("height", style.height),
            ("min_width", style.min_width),
            ("min_height", style.min_height),
            ("max_width", style.max_width),
            ("max_height", style.max_height),
        ] {
            if let Some(dim) = value {
                out.push(format!("s.{field} = {};", dimension(dim)));
            }
        }
        if !matches!(node.widget, Widget::ScrollView) {
            if let Some(ref tok) = style.tokens.padding
                && let Some(expr) = self.space_token_expr(tok)
            {
                out.push(format!("s = s.padding({expr});"));
            } else if let Some(edges) = &style.padding {
                self.push_padding_stmts(edges, &mut out);
            }
        }
        if let Some(ref tok) = style.tokens.margin {
            if let Some(slot) = crate::tokens::SpacingTokenSlot::parse(tok) {
                ctx.needs_theme = true;
                out.push(format!(
                    "s = s.margin(theme.spacing().{});",
                    slot.theme_field()
                ));
            } else if let Some(px) = self.tokens.resolve_spacing(tok) {
                let ident = self.claim_f32_token_const("TOKEN_SPACE_", tok, px);
                out.push(format!("s = s.margin({ident});"));
            } else if let Some(edges) = &style.margin {
                self.push_margin_stmts(edges, &mut out);
            }
        } else if let Some(edges) = &style.margin {
            self.push_margin_stmts(edges, &mut out);
        }
        for (method, value) in [
            ("flex_grow", style.flex_grow),
            ("flex_shrink", style.flex_shrink),
        ] {
            if let Some(v) = value {
                out.push(format!("s = s.{method}({});", float(v)));
            }
        }
        if let Some(dim) = style.flex_basis {
            out.push(format!("s.flex_basis = {};", dimension(dim)));
        }
        if let Some(wrap) = style.flex_wrap {
            out.push(format!("s = s.flex_wrap({});", flex_wrap(wrap)));
        }
        if let Some((param, ComponentPropKind::F32 { .. })) =
            resolve_prop_param(node, "style.opacity", ctx)
        {
            out.push(format!("s = s.subtree_opacity({param}.clamp(0.0, 1.0));"));
        } else if let Some(ref tok) = style.tokens.opacity
            && let Some(val) = self.tokens.resolve_opacity(tok)
        {
            let ident = self.claim_f32_token_const("TOKEN_OPACITY_", tok, val);
            out.push(format!("s = s.subtree_opacity({ident});"));
        } else if let Some(v) = style.opacity {
            out.push(format!("s = s.subtree_opacity({});", float(v)));
        }
        if let Some((param, ComponentPropKind::F32 { .. })) =
            resolve_prop_param(node, "style.corner_radius", ctx)
        {
            out.push(format!(
                "s = s.corner_radius(Radius::Px({param}.max(0.0)));"
            ));
        } else if let Some(ref tok) = style.tokens.corner_radius
            && let Some(expr) = self.radius_token_expr(tok)
        {
            out.push(format!("s = s.corner_radius({expr});"));
        } else if let Some(r) = style.corner_radius {
            out.push(format!("s = s.corner_radius({});", self.radius(r)));
        }
        if let Some(lvl) = style.shadow {
            if lvl == crate::description::ShadowToken::None {
                out.push("s.clear_box_shadows();".to_string());
            } else {
                ctx.needs_theme = true;
                out.push(format!(
                    "let shadow = theme.shadow_preset({});",
                    lvl.rust_expr()
                ));
                out.push("if shadow.softness > 0.0 || shadow.color.a > 0.0 {".to_string());
                out.push(
                    "    s = s.shadow(shadow.softness, shadow.color, shadow.offset);".to_string(),
                );
                out.push("}".to_string());
            }
        }
        let non_panel_mat = if matches!(node.widget, Widget::Panel { .. }) {
            None
        } else {
            style
                .material
                .as_ref()
                .and_then(|r| self.material_expr(r).map(|expr| (r, expr)))
        };

        let border_colors: [String; 4] = if let Some((param, ComponentPropKind::Color { .. })) =
            resolve_prop_param(node, "style.border_color", ctx)
        {
            [param.clone(), param.clone(), param.clone(), param]
        } else {
            match &style.border_color {
                Some(bc) => {
                    let arr = bc.to_array();
                    [
                        self.color_source(arr[0], ctx)
                            .unwrap_or_else(|| DEFAULT_BORDER_COLOR.to_string()),
                        self.color_source(arr[1], ctx)
                            .unwrap_or_else(|| DEFAULT_BORDER_COLOR.to_string()),
                        self.color_source(arr[2], ctx)
                            .unwrap_or_else(|| DEFAULT_BORDER_COLOR.to_string()),
                        self.color_source(arr[3], ctx)
                            .unwrap_or_else(|| DEFAULT_BORDER_COLOR.to_string()),
                    ]
                }
                None => std::array::from_fn(|_| DEFAULT_BORDER_COLOR.to_string()),
            }
        };

        if let Some((mat_ref, mut mat_expr)) = non_panel_mat {
            if let Some(edges) = &style.border_width {
                let widths = edges.to_array();
                let colors = &border_colors;
                let uniform = widths.iter().all(|&w| (w - widths[0]).abs() < 1e-4)
                    && colors.iter().all(|c| c == &colors[0]);
                if uniform {
                    mat_expr.push_str(&format!(".border({}, {})", float(widths[0]), colors[0]));
                } else {
                    if widths.iter().any(|&w| w <= 0.0) {
                        mat_expr.push_str(".border(0.0, Color::TRANSPARENT)");
                    }
                    for (method, w, c) in [
                        ("border_top", widths[0], &colors[0]),
                        ("border_right", widths[1], &colors[1]),
                        ("border_bottom", widths[2], &colors[2]),
                        ("border_left", widths[3], &colors[3]),
                    ] {
                        if w > 0.0 {
                            mat_expr.push_str(&format!(".{method}({}, {c})", float(w)));
                        }
                    }
                }
            }
            if self.material_has_backdrop(mat_ref) && style.background.is_none() {
                out.push("s = s.background(Color::TRANSPARENT);".to_string());
            }
            out.push(format!("s = s.with_material({mat_expr});"));
        } else if let Some(edges) = &style.border_width {
            let widths = edges.to_array();
            let colors = &border_colors;
            let uniform = widths.iter().all(|&w| (w - widths[0]).abs() < 1e-4)
                && colors.iter().all(|c| c == &colors[0]);
            if uniform {
                out.push(format!(
                    "s = s.border({}, {});",
                    float(widths[0]),
                    colors[0]
                ));
            } else {
                if widths.iter().any(|&w| w <= 0.0) {
                    out.push("s = s.border(0.0, Color::TRANSPARENT);".to_string());
                }
                let (end_method, start_method) = if self.logical_edges {
                    ("border_inline_end", "border_inline_start")
                } else {
                    ("border_right", "border_left")
                };
                for (method, w, c) in [
                    ("border_top", widths[0], &colors[0]),
                    (end_method, widths[1], &colors[1]),
                    ("border_bottom", widths[2], &colors[2]),
                    (start_method, widths[3], &colors[3]),
                ] {
                    if w > 0.0 {
                        out.push(format!("s = s.{method}({}, {c});", float(w)));
                    }
                }
            }
        }
        if let Some(color) =
            self.bound_color_source(node, "style.background", style.background.as_ref(), ctx)
        {
            out.push(format!("s = s.background({color});"));
        }
        // A label colours its own text through `Label::color`; setting it again
        // through the style would say the same thing twice.
        if !matches!(node.widget, Widget::Label { .. })
            && let Some(color) =
                self.bound_color_source(node, "style.text_color", style.text_color.as_ref(), ctx)
        {
            out.push(format!("s = s.text_color({color});"));
        }
        if let Some(align) = style.align_items {
            out.push(format!("s = s.align({});", align_items(align)));
        }
        if let Some(justify) = style.justify_content {
            out.push(format!("s = s.justify({});", justify_content(justify)));
        }
        if let Some(dir) = style.direction {
            out.push(format!("s = s.direction({});", dir.rust_expr()));
        }
        // 3D & Perspective
        let is_override = base_style.is_some();
        if let Some(d) = style.perspective {
            out.push(format!("s = s.perspective({});", float(d.max(1.0))));
        }
        if let Some([ox, oy]) = style.perspective_origin
            && (is_override || (ox - 0.5).abs() > 1e-4 || (oy - 0.5).abs() > 1e-4)
        {
            out.push(format!(
                "s = s.perspective_origin({}, {});",
                float(ox),
                float(oy)
            ));
        }
        match style.transform_style {
            Some(TransformStyleKind::Preserve3d) => {
                out.push("s = s.preserve_3d();".to_string());
            }
            Some(TransformStyleKind::Flat) if is_override => {
                out.push("s = s.transform_style(TransformStyle::Flat);".to_string());
            }
            _ => {}
        }
        if style.rotation_x_deg.is_some()
            || style.rotation_y_deg.is_some()
            || style.rotation_z_deg.is_some()
        {
            let rx = style
                .rotation_x_deg
                .or_else(|| base_style.and_then(|b| b.rotation_x_deg))
                .unwrap_or(0.0);
            let ry = style
                .rotation_y_deg
                .or_else(|| base_style.and_then(|b| b.rotation_y_deg))
                .unwrap_or(0.0);
            let rz = style
                .rotation_z_deg
                .or_else(|| base_style.and_then(|b| b.rotation_z_deg))
                .unwrap_or(0.0);
            if rx.abs() > 1e-4 || ry.abs() > 1e-4 || rz.abs() > 1e-4 {
                out.push(format!(
                    "s = s.rotation_3d(Rotation3D::euler({}, {}, {}));",
                    float(rx),
                    float(ry),
                    float(rz)
                ));
            } else if is_override {
                out.push("s = s.rotation_3d(Rotation3D::None);".to_string());
            }
        }
        if let Some(z) = style.translate_z
            && (is_override || z.abs() > 1e-4)
        {
            out.push(format!("s = s.translate_z({});", float(z)));
        }
        match style.backface_visibility {
            Some(BackfaceVisibilityKind::Hidden) => {
                out.push("s = s.backface_hidden();".to_string());
            }
            Some(BackfaceVisibilityKind::Visible) if is_override => {
                out.push("s = s.backface_visibility(BackfaceVisibility::Visible);".to_string());
            }
            _ => {}
        }
        // A widget that has its own disabled state uses it — the theme draws
        // the control as disabled and stops it responding. Anything else is
        // dimmed and made inert, which is the canvas's dimming plus the part a
        // preview has no need for.
        if matches!(style.disabled, Some(true)) && !takes_disabled(&node.widget) {
            out.push("s = s.inert();".to_string());
            out.push("let dimmed = s.subtree_opacity * 0.5;".to_string());
            out.push("s = s.subtree_opacity(dimmed);".to_string());
        }
        out
    }

    /// Attaches `.validation(...)`, `.on_change(...)`, and `.on_blur(...)`
    /// builder calls for a validated input and registers its helper metadata.
    #[allow(clippy::too_many_arguments)]
    fn attach_validation(
        &mut self,
        mut expr: Expr,
        node: &WidgetNode,
        ctx: &mut NodeContext,
        field_path: &str,
        kind: ValidatedInputKind,
        on_change_event: Option<LoweredEvent>,
        change_params: &str,
    ) -> Expr {
        let state_field = self.ensure_validation_field(ctx);
        let field_key = field_path
            .strip_prefix("state.ui.")
            .unwrap_or(field_path)
            .to_string();
        let trigger = node.validation_trigger;
        let rules: Vec<Expr> = node.validation.iter().map(lower_validation_rule).collect();

        expr = expr.method(
            "validation",
            vec![Expr::call(
                format!("state.ui.{state_field}.result"),
                vec![string(&field_key)],
            )],
        );

        let needs_change_helper = trigger != ValidationTrigger::OnSubmit;
        let stored_on_change = if needs_change_helper {
            let call = Expr::Block {
                stmts: vec!["let state = state.clone();".to_string()],
                tail: Box::new(Expr::Closure {
                    params: change_params.to_string(),
                    body: Box::new(Expr::call(
                        format!("validate_{field_key}_change"),
                        vec![Expr::atom("&state"), Expr::atom("v")],
                    )),
                }),
            };
            expr = expr.method("on_change", vec![call]);
            on_change_event
        } else {
            if let Some(event) = on_change_event {
                let ignore_params = if change_params == "move |_, v|" {
                    "move |_, _|"
                } else {
                    "move |_|"
                };
                expr = expr.method("on_change", vec![handler(&event, ignore_params)]);
            }
            None
        };

        if trigger == ValidationTrigger::OnBlur {
            let blur = Expr::Block {
                stmts: vec!["let state = state.clone();".to_string()],
                tail: Box::new(Expr::Closure {
                    params: "move ||".to_string(),
                    body: Box::new(Expr::call(
                        format!("validate_{field_key}_blur"),
                        vec![Expr::atom("&state")],
                    )),
                }),
            };
            expr = expr.method("on_blur", vec![blur]);
        }

        self.validated_fields.push(ValidatedField {
            screen_idx: ctx.screen_idx,
            field_key,
            state_field,
            trigger,
            kind,
            on_change_event: stored_on_change,
            rules,
        });

        expr
    }

    /// The `let ts = …` line a control needs when it names a type-ramp tier,
    /// or `None` when its text needs no resolved style.
    fn tier_binding(&self, style: &NodeStyle, node: &WidgetNode) -> Option<String> {
        let tier = style.text_tier?;
        takes_resolved_text(&node.widget)
            .then(|| format!("let ts = theme.text_style({});", text_tier(tier)))
    }
}

/// Active component master context while lowering a [`ComponentDef`] body.
struct ComponentScope<'a> {
    def: &'a ComponentDef,
    /// `prop.name -> sanitized Rust parameter identifier`
    prop_params: HashMap<String, String>,
    /// `event.name -> (sanitized Rust parameter identifier, needs_rc)`
    event_params: HashMap<String, (String, bool)>,
    /// Parameter name for `ComponentSlot` children (`"children"` or `"children_2"`).
    slot_param: String,
    /// Prop names referenced during lowering (unreferenced props get a `_` prefix).
    used_props: HashSet<String>,
    /// Event names referenced during lowering (unreferenced events get a `_` prefix).
    used_events: HashSet<String>,
    /// Whether `ComponentSlot` was lowered in the body.
    used_slot: bool,
    /// Component-local state fields (emitted as `pub struct <Name>State` if non-empty).
    comp_fields: Vec<UiField>,
    comp_field_names: Deduper,
}

/// Enclosing repeater frame used to compose globally unique keys and
/// capture outer loop items for nested repeaters.
struct RepeaterFrame {
    item_var: String,
    prefix: String,
    key_expr: String,
}

/// What the enclosing view function has to provide for the node being lowered.
struct NodeContext<'a> {
    screen_idx: usize,
    screen: &'a str,
    screen_slug: String,
    needs_theme: bool,
    uses_cx: bool,
    uses_state: bool,
    /// True inside a `component(..., { let state = state.clone(); move || ... })`
    /// closure where `state` is owned `AppState` rather than `&AppState`.
    state_is_owned: bool,
    is_shell: bool,
    in_shell_chrome: bool,
    uses_outlet: bool,
    is_elevated_overlay_root: bool,
    in_repeater: bool,
    repeater_stack: Vec<RepeaterFrame>,
    component_keys: Deduper,
    /// True when the enclosing screen/component has conditional sibling
    /// `ScrollView`s that could shift `lumina-ui`'s positional auto-keys across
    /// breakpoint or state transitions.
    disambiguate_scroll_keys: bool,
    component: Option<ComponentScope<'a>>,
}

/// Returns true when a screen/component tree has two or more `ScrollView`s and
/// at least one sits inside a conditional branch (responsive visibility,
/// component visibility prop, or a named node state), where positional
/// auto-keys in `lumina-ui` could shift across toggles.
fn has_conditional_sibling_scroll_views(root: &WidgetNode) -> bool {
    fn walk(node: &WidgetNode, under_cond: bool, total: &mut usize, any_cond: &mut bool) {
        if node.is_hidden_everywhere() {
            return;
        }
        let node_cond = under_cond
            || visibility_condition(node).is_some()
            || bound_expr(node, "visible").is_some()
            || !node.states.is_empty();
        if matches!(node.widget, Widget::ScrollView) {
            *total += 1;
            if node_cond {
                *any_cond = true;
            }
        }
        for child in &node.children {
            walk(child, node_cond, total, any_cond);
        }
        for variant in node.states.values() {
            if !variant.hidden {
                if matches!(variant.widget, Widget::ScrollView) {
                    *total += 1;
                    *any_cond = true;
                }
                for child in &variant.children {
                    walk(child, true, total, any_cond);
                }
            }
        }
    }
    let mut total = 0usize;
    let mut any_cond = false;
    walk(root, false, &mut total, &mut any_cond);
    total >= 2 && any_cond
}

fn scroll_view_key_prefix(node: &WidgetNode, ctx: &mut NodeContext<'_>) -> Option<String> {
    if !ctx.disambiguate_scroll_keys {
        return None;
    }
    let base = node
        .name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(field_ident)
        .unwrap_or_else(|| "scroll".to_string());
    Some(ctx.component_keys.unique(&base))
}

impl NodeContext<'_> {
    fn claim_slot_param(&mut self) -> Option<String> {
        let scope = self.component.as_mut()?;
        scope.used_slot = true;
        Some(scope.slot_param.clone())
    }
}

/// A node's wired events, handed out one at a time so that an event the widget
/// has nowhere to attach is reported rather than silently dropped.
struct WiredEvents {
    remaining: std::collections::BTreeMap<String, LoweredEvent>,
    screen: String,
    widget: &'static str,
}

impl WiredEvents {
    #[allow(clippy::too_many_arguments)]
    fn new(
        node: &WidgetNode,
        screen: &str,
        idents: &super::idents::IdentMap,
        is_adaptive: bool,
        transitions: &TransitionPlan,
        overlays: &OverlayPlan,
        windows: &WindowPlan,
        mut comp_scope: Option<&mut ComponentScope<'_>>,
    ) -> Result<Self, ExportError> {
        let mut remaining = std::collections::BTreeMap::new();
        for (name, action) in &node.events {
            let lowered = if let EventAction::ComponentEvent { name: ev_name } = action {
                if let Some(ref mut scope) = comp_scope
                    && let Some((param_ident, needs_rc)) = scope.event_params.get(ev_name).cloned()
                {
                    scope.used_events.insert(ev_name.clone());
                    LoweredEvent {
                        bindings: if needs_rc {
                            vec![format!("let {param_ident} = {param_ident}.clone();")]
                        } else {
                            Vec::new()
                        },
                        pre_stmts: Vec::new(),
                        call: format!("{param_ident}()"),
                        block_body: false,
                    }
                } else {
                    LoweredEvent {
                        bindings: Vec::new(),
                        pre_stmts: Vec::new(),
                        call: "()".to_string(),
                        block_body: false,
                    }
                }
            } else {
                lower_event(
                    action,
                    screen,
                    name,
                    idents,
                    is_adaptive,
                    transitions,
                    overlays,
                    windows,
                )?
            };
            remaining.insert(name.clone(), lowered);
        }
        Ok(Self {
            remaining,
            screen: screen.to_string(),
            widget: node.widget.type_name(),
        })
    }

    fn uses_cx(&self) -> bool {
        self.remaining.values().any(|ev| {
            ev.bindings
                .iter()
                .any(|b| b.contains("cx.") || b.contains("cx.clone()"))
        })
    }

    fn uses_state(&self) -> bool {
        self.remaining.values().any(|ev| {
            ev.bindings
                .iter()
                .any(|b| b.contains("state.") || b.contains("state.clone()"))
        })
    }

    /// The lowered event bound to `name`, removed from the set still to place.
    fn take(&mut self, name: &str) -> Option<LoweredEvent> {
        self.remaining.remove(name)
    }

    /// Drops any remaining events (used by `ComponentInstance` for stale event keys).
    fn clear(&mut self) {
        self.remaining.clear();
    }

    /// Fails if the widget left an event unplaced — the binding would have
    /// been dropped from the exported app without a word.
    fn finish(mut self) -> Result<(), ExportError> {
        match self.remaining.pop_first() {
            Some((event_name, _)) => Err(ExportError::UnsupportedEvent {
                source_screen: self.screen,
                event_name,
                widget: self.widget.to_string(),
            }),
            None => Ok(()),
        }
    }
}

/// Lowered container children: a static list (`vec![...]`), a repeater iterator
/// chain (`collection.iter().map(...).collect::<Vec<_>>()`), or a direct `Vec<View>`
/// slot parameter (`children`).
enum ChildrenExpr {
    Static(Vec<Expr>),
    Iter { expr: Expr, toolbar_expr: Expr },
    Slot(String),
}

impl ChildrenExpr {
    fn into_vec_expr(self) -> Expr {
        match self {
            Self::Static(list) => Expr::Vector(list),
            Self::Iter { expr, .. } => expr,
            Self::Slot(var) => Expr::atom(var),
        }
    }
}

/// Builds `{collection}.get().into_iter()` / `.iter()` with `.map(...)` or
/// `.flat_map(...)` and `.collect::<Vec<_>>()` for a repeater container.
#[allow(clippy::too_many_arguments)]
fn build_repeater_iter(
    collection: &str,
    params: &str,
    use_into_iter: bool,
    enumerate: bool,
    children: Vec<Expr>,
    wrap_toolbar: bool,
) -> Expr {
    let mut children = children;
    if wrap_toolbar {
        children = children
            .into_iter()
            .map(|c| Expr::call("ToolbarItem::custom", vec![c]))
            .collect();
    }
    if children.is_empty() {
        return Expr::Vector(Vec::new());
    }
    let mut head = if super::idents::state_repeater_field(collection).is_some() {
        let iter_method = if use_into_iter { "into_iter" } else { "iter" };
        Expr::path_chain(collection)
            .method0("get")
            .method0(iter_method)
    } else {
        Expr::path_chain(collection).method0("iter")
    };
    if enumerate {
        head = head.method0("enumerate");
    }
    if children.len() == 1 {
        let body = children.remove(0);
        head.method(
            "map",
            vec![Expr::Closure {
                params: params.to_string(),
                body: Box::new(body),
            }],
        )
        .method0("collect::<Vec<_>>")
    } else {
        head.method(
            "flat_map",
            vec![Expr::Closure {
                params: params.to_string(),
                body: Box::new(Expr::Vector(children)),
            }],
        )
        .method0("collect::<Vec<_>>")
    }
}

/// Returns `true` when `node` is a `RouteOutlet` or contains a visible
/// `RouteOutlet` descendant.
fn node_contains_outlet(node: &WidgetNode) -> bool {
    if node.is_hidden_everywhere() {
        return false;
    }
    if matches!(node.widget, Widget::RouteOutlet) {
        return true;
    }
    node.children.iter().any(node_contains_outlet) || node.states.values().any(node_contains_outlet)
}

/// Chooses an index variable name (`idx`, `idx2`, ...) that does not collide
/// with `item_var` or any enclosing repeater's loop or index identifiers.
fn choose_repeater_idx_var(item_var: &str, stack: &[RepeaterFrame]) -> String {
    let clashes = |cand: &str| {
        cand == item_var
            || stack
                .iter()
                .any(|f| f.item_var == cand || f.key_expr == cand)
    };
    if !clashes("idx") {
        return "idx".to_string();
    }
    let mut n = 2u32;
    loop {
        let cand = format!("idx{n}");
        if !clashes(&cand) {
            return cand;
        }
        n += 1;
    }
}

/// Formats a `format!(...)` key expression combining all enclosing repeater
/// frames and the current repeater's `(prefix, key_expr)`, inlining bare
/// identifiers so generated code passes `clippy::uninlined_format_args`.
fn build_repeater_key_format(
    stack: &[RepeaterFrame],
    prefix: &str,
    key_expr: &str,
    child_idx: usize,
    visible_count: usize,
) -> String {
    let mut fmt = String::new();
    let mut pos_args: Vec<&str> = Vec::new();
    let segments = stack
        .iter()
        .map(|f| (f.prefix.as_str(), f.key_expr.as_str()))
        .chain(std::iter::once((prefix, key_expr)));
    for (i, (seg_prefix, seg_expr)) in segments.enumerate() {
        if i > 0 {
            fmt.push('.');
        }
        fmt.push_str(seg_prefix);
        fmt.push('.');
        if super::idents::is_simple_rust_ident(seg_expr) {
            fmt.push('{');
            fmt.push_str(seg_expr);
            fmt.push('}');
        } else {
            fmt.push_str("{}");
            pos_args.push(seg_expr);
        }
    }
    if visible_count > 1 {
        fmt.push('-');
        fmt.push_str(&child_idx.to_string());
    }
    if pos_args.is_empty() {
        format!("format!(\"{fmt}\")")
    } else {
        format!("format!(\"{fmt}\", {})", pos_args.join(", "))
    }
}

/// Wraps a lowered subtree in `component(key_expr, ...)` with optional
/// `let ... = ...;` captures and inner `let theme = ThemeContext::current_theme();`.
fn wrap_in_component_call(
    key_expr: Expr,
    body: Expr,
    captures: Vec<String>,
    needs_theme: bool,
) -> Expr {
    let closure_body = if needs_theme {
        let theme_stmt = "let theme = ThemeContext::current_theme();".to_string();
        match body {
            Expr::Block { mut stmts, tail } => {
                stmts.insert(0, theme_stmt);
                Expr::Block { stmts, tail }
            }
            Expr::StmtsBlock { mut stmts, tail } => {
                stmts.insert(0, BlockStmt::Raw(theme_stmt));
                Expr::StmtsBlock { stmts, tail }
            }
            other => Expr::Block {
                stmts: vec![theme_stmt],
                tail: Box::new(other),
            },
        }
    } else {
        body
    };
    let closure = Expr::Closure {
        params: "move ||".to_string(),
        body: Box::new(closure_body),
    };
    let build_arg = if captures.is_empty() {
        closure
    } else {
        Expr::Block {
            stmts: captures,
            tail: Box::new(closure),
        }
    };
    Expr::call("component", vec![key_expr, build_arg])
}

/// Returns `true` if `expr` references `ident` as a free Rust identifier
/// (skipping string/char literals, `.field` accesses, and `::path` segments).
fn expr_uses_ident(expr: &Expr, ident: &str) -> bool {
    match expr {
        Expr::Atom(text) => text_uses_ident(text, ident),
        Expr::Call { name, args } => {
            text_uses_ident(name, ident) || args.iter().any(|a| expr_uses_ident(a, ident))
        }
        Expr::Vector(items) | Expr::Slice(items) => items.iter().any(|i| expr_uses_ident(i, ident)),
        Expr::Chain { head, links } => {
            expr_uses_ident(head, ident)
                || links
                    .iter()
                    .any(|l| l.args.iter().any(|a| expr_uses_ident(a, ident)))
        }
        Expr::Block { stmts, tail } => {
            stmts.iter().any(|s| text_uses_ident(s, ident)) || expr_uses_ident(tail, ident)
        }
        Expr::StmtsBlock { stmts, tail } => {
            stmts.iter().any(|s| block_stmt_uses_ident(s, ident)) || expr_uses_ident(tail, ident)
        }
        Expr::IfElse {
            cond,
            then_branch,
            else_branch,
        } => {
            text_uses_ident(cond, ident)
                || expr_uses_ident(then_branch, ident)
                || expr_uses_ident(else_branch, ident)
        }
        Expr::Closure { body, .. } => expr_uses_ident(body, ident),
        Expr::Match { scrutinee, arms } => {
            text_uses_ident(scrutinee, ident)
                || arms.iter().any(|(_, arm)| expr_uses_ident(arm, ident))
        }
    }
}

fn block_stmt_uses_ident(stmt: &BlockStmt, ident: &str) -> bool {
    match stmt {
        BlockStmt::Raw(s) => text_uses_ident(s, ident),
        BlockStmt::Let { value, .. } => expr_uses_ident(value, ident),
        BlockStmt::Expr(e) => expr_uses_ident(e, ident),
        BlockStmt::If { cond, body } => {
            text_uses_ident(cond, ident) || body.iter().any(|s| block_stmt_uses_ident(s, ident))
        }
    }
}

fn text_uses_ident(text: &str, ident: &str) -> bool {
    if ident.is_empty() || !text.contains(ident) {
        return false;
    }
    let bytes = text.as_bytes();
    let ident_bytes = ident.as_bytes();
    let is_id = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => {
                i += 1;
                while i < bytes.len() {
                    if bytes[i] == b'\\' {
                        i += 2;
                    } else if bytes[i] == b'"' {
                        i += 1;
                        break;
                    } else {
                        i += 1;
                    }
                }
            }
            b'\'' => {
                // Distinguish char literal `'x'` / `'\n'` from lifetime `'a`.
                if i + 2 < bytes.len() && bytes[i + 1] == b'\\' {
                    i += 2;
                    while i < bytes.len() && bytes[i] != b'\'' {
                        i += 1;
                    }
                    if i < bytes.len() {
                        i += 1;
                    }
                } else if i + 2 < bytes.len() && bytes[i + 2] == b'\'' {
                    i += 3;
                } else {
                    i += 1;
                }
            }
            b if is_id(b) => {
                let start = i;
                while i < bytes.len() && is_id(bytes[i]) {
                    i += 1;
                }
                if &bytes[start..i] == ident_bytes {
                    let prev_non_ws = bytes[..start]
                        .iter()
                        .rposition(|c| !c.is_ascii_whitespace());
                    let prev = prev_non_ws.map(|idx| bytes[idx]);
                    if !matches!(prev, Some(b'.') | Some(b':')) {
                        return true;
                    }
                }
            }
            _ => i += 1,
        }
    }
    false
}

fn prop_rust_ty(kind: &ComponentPropKind) -> &'static str {
    match kind {
        ComponentPropKind::String { .. }
        | ComponentPropKind::Enum { .. }
        | ComponentPropKind::Image { .. } => "&str",
        ComponentPropKind::Bool { .. } => "bool",
        ComponentPropKind::F32 { .. } => "f32",
        ComponentPropKind::Color { .. } => "Color",
        ComponentPropKind::Icon { .. } => "IconSource",
    }
}

#[derive(Default)]
struct ComponentEventUsage {
    count: usize,
    shared_context: bool,
}

impl ComponentEventUsage {
    fn needs_rc(&self) -> bool {
        self.count > 1 || (self.count > 0 && self.shared_context)
    }
}

fn scan_component_event_usage(
    node: &WidgetNode,
    in_shared: bool,
) -> HashMap<String, ComponentEventUsage> {
    fn walk(node: &WidgetNode, in_shared: bool, out: &mut HashMap<String, ComponentEventUsage>) {
        if node.is_hidden_everywhere() {
            return;
        }
        let node_shared = in_shared || responsive_touches_widget_builder(node);
        for action in node.events.values() {
            if let EventAction::ComponentEvent { name } = action {
                let entry = out.entry(name.clone()).or_default();
                entry.count += 1;
                entry.shared_context |= node_shared;
            }
        }
        let child_shared = in_shared || node.repeater.is_some();
        for child in &node.children {
            walk(child, child_shared, out);
        }
        for variant in node.states.values() {
            walk(variant, true, out);
        }
    }
    let mut out = HashMap::new();
    walk(node, in_shared, &mut out);
    out
}

fn resolve_prop_param(
    node: &WidgetNode,
    key: &str,
    ctx: &mut NodeContext,
) -> Option<(String, ComponentPropKind)> {
    let raw = node.bindings.get(key)?;
    let prop_name = parse_prop_binding(raw)?;
    let scope = ctx.component.as_mut()?;
    let prop_def = scope.def.props.iter().find(|p| p.name == prop_name)?;
    let param_ident = scope.prop_params.get(prop_name)?.clone();
    scope.used_props.insert(prop_name.to_string());
    Some((param_ident, prop_def.kind.clone()))
}

fn has_prop_visibility(node: &WidgetNode, ctx: &NodeContext) -> bool {
    let Some(scope) = ctx.component.as_ref() else {
        return false;
    };
    let Some(raw) = node.bindings.get("visible") else {
        return false;
    };
    let Some(prop_name) = parse_prop_binding(raw) else {
        return false;
    };
    scope
        .def
        .props
        .iter()
        .any(|p| p.name == prop_name && matches!(p.kind, ComponentPropKind::Bool { .. }))
}

fn combined_visibility_cond(node: &WidgetNode, ctx: &mut NodeContext) -> Option<String> {
    let resp = visibility_condition(node);
    let prop = resolve_prop_param(node, "visible", ctx)
        .and_then(|(param, kind)| matches!(kind, ComponentPropKind::Bool { .. }).then_some(param));
    match (resp, prop) {
        (Some(r), Some(p)) => Some(format!("{r} && {p}")),
        (Some(r), None) => Some(r),
        (None, Some(p)) => Some(p),
        (None, None) => None,
    }
}

fn bound_expr<'a>(node: &'a WidgetNode, key: &str) -> Option<&'a str> {
    node.bindings
        .get(key)
        .map(String::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn bound_str_ctx(node: &WidgetNode, key: &str, fallback: &str, ctx: &mut NodeContext) -> Expr {
    if let Some((param, kind)) = resolve_prop_param(node, key, ctx) {
        return match kind {
            ComponentPropKind::String { .. }
            | ComponentPropKind::Enum { .. }
            | ComponentPropKind::Image { .. } => Expr::atom(param),
            ComponentPropKind::Bool { .. } | ComponentPropKind::F32 { .. } => {
                Expr::atom(format!("&{param}.to_string()"))
            }
            _ => string(fallback),
        };
    }
    match bound_expr(node, key) {
        Some(expr) => {
            if let Some(msg_id) = crate::description::parse_i18n_binding(expr) {
                Expr::atom(format!("&lumina_ui::i18n::t({})", string(msg_id).render(0)))
            } else {
                Expr::atom(format!("&{expr}"))
            }
        }
        None => string(fallback),
    }
}

fn bound_opt_str_ctx(
    node: &WidgetNode,
    key: &str,
    fallback: Option<&str>,
    ctx: &mut NodeContext,
) -> Option<Expr> {
    if let Some((param, kind)) = resolve_prop_param(node, key, ctx) {
        return match kind {
            ComponentPropKind::String { .. }
            | ComponentPropKind::Enum { .. }
            | ComponentPropKind::Image { .. } => Some(Expr::atom(param)),
            ComponentPropKind::Bool { .. } | ComponentPropKind::F32 { .. } => {
                Some(Expr::atom(format!("&{param}.to_string()")))
            }
            _ => fallback.map(string),
        };
    }
    match bound_expr(node, key) {
        Some(expr) => {
            if let Some(msg_id) = crate::description::parse_i18n_binding(expr) {
                Some(Expr::atom(format!(
                    "&lumina_ui::i18n::t({})",
                    string(msg_id).render(0)
                )))
            } else {
                Some(Expr::atom(format!("&{expr}")))
            }
        }
        None => fallback.map(string),
    }
}

fn bound_val_ctx(node: &WidgetNode, key: &str, fallback: Expr, ctx: &mut NodeContext) -> Expr {
    if let Some((param, _)) = resolve_prop_param(node, key, ctx) {
        return Expr::atom(param);
    }
    match bound_expr(node, key) {
        Some(expr) => Expr::atom(expr),
        None => fallback,
    }
}

fn bound_opt_val_ctx(
    node: &WidgetNode,
    key: &str,
    fallback: Option<Expr>,
    ctx: &mut NodeContext,
) -> Option<Expr> {
    if let Some((param, _)) = resolve_prop_param(node, key, ctx) {
        return Some(Expr::atom(param));
    }
    match bound_expr(node, key) {
        Some(expr) => Some(Expr::atom(expr)),
        None => fallback,
    }
}

/// The two panes of a split view. Children past the second share the second
/// pane, so no part of the design is dropped.
fn split_panes(children: Vec<Expr>) -> (Expr, Expr) {
    let empty = || Expr::call0("View::new");
    let mut panes = children.into_iter();
    let first = panes.next().unwrap_or_else(empty);
    let mut rest: Vec<Expr> = panes.collect();
    let second = match rest.len() {
        0 => empty(),
        1 => rest.remove(0),
        _ => stack_of("vstack", rest),
    };
    (first, second)
}

/// `vstack(vec![…]).build()`, the container a widget that takes one `View`
/// wraps its children in.
fn stack_of(name: &str, children: Vec<Expr>) -> Expr {
    Expr::call(name, vec![Expr::Vector(children)]).method0("build")
}

/// Attaches explicit accessibility metadata (`.role`, `.label`,
/// `.a11y_description`, `.a11y_hidden`, `.focusable`) when configured on `node`.
fn apply_accessibility(node: &WidgetNode, mut expr: Expr) -> Expr {
    if node.accessibility.is_empty() {
        return expr;
    }
    if let Some(role) = node.accessibility.role {
        expr = expr.method("role", vec![Expr::atom(role.rust_expr())]);
    }
    if !crate::widget_render::widget_consumes_a11y_label(&node.widget)
        && let Some(label) = node.accessibility.effective_label()
    {
        expr = expr.method("label", vec![string(label)]);
    }
    if let Some(desc) = node.accessibility.effective_description() {
        expr = expr.method("a11y_description", vec![string(desc)]);
    }
    if node.accessibility.hidden {
        expr = expr.method("a11y_hidden", vec![Expr::atom("true")]);
    }
    if node.accessibility.focusable
        || node
            .accessibility
            .role
            .is_some_and(crate::description::AccessibleRole::is_interactive)
    {
        expr = expr.method("focusable", vec![Expr::atom("true")]);
    }
    expr
}

/// Wraps `expr` in a `Tooltip::new(...)` chain when `node.tooltip` is active.
fn wrap_tooltip(node: &WidgetNode, expr: Expr) -> Expr {
    if let Some(cfg) = node.tooltip.as_ref().filter(|t| t.is_active()) {
        let mut tt = Expr::call("Tooltip::new", vec![string(&cfg.text)]);
        if let Some(sc) = cfg.shortcut.as_deref().filter(|s| !s.is_empty()) {
            tt = tt.method("shortcut", vec![string(sc)]);
        }
        if cfg.placement != TooltipPlacement::Above {
            tt = tt.method(
                "placement",
                vec![Expr::atom(cfg.placement.alignment_expr())],
            );
        }
        tt.method("trigger", vec![expr]).method0("build")
    } else {
        expr
    }
}

/// Returns a Rust boolean condition under which `node` is visible when its
/// visibility varies across `Compact` / `Regular` / `Expanded` (§1.10).
fn visibility_condition(node: &WidgetNode) -> Option<String> {
    let vis: Vec<ResponsiveSizeClass> = ResponsiveSizeClass::ALL
        .into_iter()
        .filter(|&c| !node.is_hidden_at(c))
        .collect();
    match vis.as_slice() {
        [] | [_, _, _] => None,
        [only] => Some(format!("width_class() == {}", only.rust_variant())),
        [a, b] => {
            let hidden = ResponsiveSizeClass::ALL
                .into_iter()
                .find(|c| *c != *a && *c != *b)?;
            Some(format!("width_class() != {}", hidden.rust_variant()))
        }
        _ => None,
    }
}

/// Returns `true` when any responsive override on `node` touches style fields
/// consumed directly by the widget builder (rather than `.with_style(...)`).
/// Builds a `FontVariations::new()...` builder expression for valid 4-byte
/// ASCII axis entries in `vars`.
fn font_variations_expr(vars: &std::collections::BTreeMap<String, f32>) -> Option<Expr> {
    let mut expr = Expr::call0("FontVariations::new");
    let mut any = false;
    for (tag, &val) in vars {
        let bytes = tag.as_bytes();
        if bytes.len() != 4
            || !val.is_finite()
            || !bytes.iter().all(|b| b.is_ascii_graphic() || *b == b' ')
        {
            continue;
        }
        any = true;
        expr = match tag.as_str() {
            "wght" => expr.method("weight", vec![num(val)]),
            "wdth" => expr.method("width", vec![num(val)]),
            "slnt" => expr.method("slant", vec![num(val)]),
            "opsz" => expr.method("optical_size", vec![num(val)]),
            "GRAD" => expr.method("grade", vec![num(val)]),
            other => expr.method(
                "set",
                vec![Expr::atom(format!("b\"{}\"", escape_str(other))), num(val)],
            ),
        };
    }
    any.then_some(expr)
}

fn responsive_touches_widget_builder(node: &WidgetNode) -> bool {
    node.responsive.values().any(|ov| {
        let s = &ov.style;
        let text_builder = matches!(
            node.widget,
            Widget::Label { .. }
                | Widget::Button { .. }
                | Widget::Checkbox { .. }
                | Widget::Toggle { .. }
                | Widget::Badge { .. }
                | Widget::Chip { .. }
                | Widget::TextInput { .. }
                | Widget::TextArea { .. }
                | Widget::NumberInput { .. }
                | Widget::Select { .. }
                | Widget::Combobox { .. }
                | Widget::RadioGroup { .. }
        );
        (text_builder
            && (s.text_tier.is_some()
                || s.font_size.is_some()
                || s.font_weight.is_some()
                || s.letter_spacing.is_some()
                || s.monospace.is_some()
                || s.tabular_nums.is_some()
                || s.font_variations.is_some()))
            || (matches!(node.widget, Widget::Label { .. } | Widget::RichLabel { .. })
                && s.text_color.is_some())
            || (takes_disabled(&node.widget) && s.disabled.is_some())
            || (matches!(node.widget, Widget::Panel { .. }) && s.material.is_some())
            || (matches!(node.widget, Widget::ScrollView)
                && (s.padding.is_some() || s.tokens.padding.is_some()))
    })
}

/// Wraps `expr` in `with_direction(...)` when a container `node` with children
/// sets `style.direction` (so child widgets observe the ambient direction
/// during build in addition to `Style::direction` on the container).
fn wrap_direction(node: &WidgetNode, expr: Expr) -> Expr {
    if node.children.is_empty() {
        return expr;
    }
    let any_set = node.style.direction.is_some()
        || node
            .responsive
            .values()
            .any(|ov| ov.style.direction.is_some());
    if !any_set {
        return expr;
    }
    let dir_expr = responsive_match_expr(|class| match node.effective_style(class).direction {
        Some(d) => Expr::atom(d.rust_expr()),
        None => Expr::atom("Direction::Auto"),
    });
    Expr::call(
        "with_direction",
        vec![
            dir_expr,
            Expr::Closure {
                params: "||".to_string(),
                body: Box::new(expr),
            },
        ],
    )
}

/// Wraps `expr` in `with_control_size(...)` when `node` sets `style.control_size`
/// (either on its base style or on any responsive override).
fn wrap_control_size(node: &WidgetNode, expr: Expr) -> Expr {
    let any_set = node.style.control_size.is_some()
        || node
            .responsive
            .values()
            .any(|ov| ov.style.control_size.is_some());
    if !any_set {
        return expr;
    }
    let size_expr = responsive_match_expr(|class| match node.effective_style(class).control_size {
        Some(cs) => Expr::atom(cs.rust_expr()),
        None => Expr::call0("current_control_size"),
    });
    Expr::call(
        "with_control_size",
        vec![
            size_expr,
            Expr::Closure {
                params: "||".to_string(),
                body: Box::new(expr),
            },
        ],
    )
}

/// Evaluates `build_arm` for all three size classes and folds identical arms into
/// the most concise `match width_class()` expression (§1.10).
fn responsive_match_expr(mut build_arm: impl FnMut(ResponsiveSizeClass) -> Expr) -> Expr {
    let arms = vec![
        (
            ResponsiveSizeClass::Compact,
            build_arm(ResponsiveSizeClass::Compact),
        ),
        (
            ResponsiveSizeClass::Regular,
            build_arm(ResponsiveSizeClass::Regular),
        ),
        (
            ResponsiveSizeClass::Expanded,
            build_arm(ResponsiveSizeClass::Expanded),
        ),
    ];
    fold_responsive_arms(arms)
}

/// Collapses three `(SizeClass, Expr)` pairs into a single expression when all
/// match, a 2-arm `match` with `_ =>` when two match, or a 3-arm `match`.
fn fold_responsive_arms(mut arms: Vec<(ResponsiveSizeClass, Expr)>) -> Expr {
    if arms.len() != 3 {
        return Expr::Match {
            scrutinee: "width_class()".to_string(),
            arms: arms
                .into_iter()
                .map(|(c, e)| (c.rust_variant().to_string(), e))
                .collect(),
        };
    }
    let (c_cls, c_expr) = arms.remove(0);
    let (r_cls, r_expr) = arms.remove(0);
    let (e_cls, e_expr) = arms.remove(0);

    if c_expr == r_expr && r_expr == e_expr {
        return r_expr;
    }
    if r_expr == e_expr {
        return Expr::Match {
            scrutinee: "width_class()".to_string(),
            arms: vec![
                (c_cls.rust_variant().to_string(), c_expr),
                ("_".to_string(), r_expr),
            ],
        };
    }
    if c_expr == r_expr {
        return Expr::Match {
            scrutinee: "width_class()".to_string(),
            arms: vec![
                (e_cls.rust_variant().to_string(), e_expr),
                ("_".to_string(), r_expr),
            ],
        };
    }
    if c_expr == e_expr {
        return Expr::Match {
            scrutinee: "width_class()".to_string(),
            arms: vec![
                (r_cls.rust_variant().to_string(), r_expr),
                ("_".to_string(), c_expr),
            ],
        };
    }
    Expr::Match {
        scrutinee: "width_class()".to_string(),
        arms: vec![
            (c_cls.rust_variant().to_string(), c_expr),
            (r_cls.rust_variant().to_string(), r_expr),
            (e_cls.rust_variant().to_string(), e_expr),
        ],
    }
}

/// The closure `with_style` takes, or `None` when the node overrides nothing.
fn style_closure(stmts: &[String]) -> Option<Expr> {
    if stmts.is_empty() {
        return None;
    }
    Some(Expr::Closure {
        params: "|mut s|".to_string(),
        body: Box::new(Expr::Block {
            stmts: stmts.to_vec(),
            tail: Box::new(Expr::atom("s")),
        }),
    })
}

/// The capture block and closure an event lowers to.
fn handler(event: &LoweredEvent, params: &str) -> Expr {
    let body = if event.block_body || !event.pre_stmts.is_empty() {
        Expr::Block {
            stmts: event.pre_stmts.clone(),
            tail: Box::new(Expr::atom(event.call.clone())),
        }
    } else {
        Expr::atom(event.call.clone())
    };
    let closure = Expr::Closure {
        params: params.to_string(),
        body: Box::new(body),
    };
    if event.bindings.is_empty() {
        closure
    } else {
        Expr::Block {
            stmts: event.bindings.clone(),
            tail: Box::new(closure),
        }
    }
}

/// Sizes and weights a control's text from the ramp (design §5). A control
/// takes a resolved `TextMetrics` rather than a tier, so the tier is resolved
/// into the `ts` binding `Lowerer::tier_binding` emits.
fn control_typography(expr: Expr, style: &NodeStyle) -> Expr {
    let mut out = expr;
    match (style.text_tier, style.font_size) {
        (Some(_), Some(size)) => {
            out = out
                .method("font_size", vec![num(size)])
                .method("font_weight", vec![Expr::atom("ts.weight")]);
        }
        (Some(_), None) => {
            out = out
                .method("font_size", vec![Expr::atom("ts.size")])
                .method("font_weight", vec![Expr::atom("ts.weight")]);
        }
        (None, Some(size)) => out = out.method("font_size", vec![num(size)]),
        (None, None) => {}
    }
    if matches!(style.font_weight, Some(FontWeight::Bold)) {
        out = out.method("font_weight", vec![Expr::atom("FontWeight::Bold")]);
    }
    out
}

/// Whether the widget's builder takes a disabled state of its own.
fn takes_disabled(widget: &Widget) -> bool {
    matches!(
        widget,
        Widget::Button { .. }
            | Widget::Checkbox { .. }
            | Widget::Toggle { .. }
            | Widget::RadioGroup { .. }
            | Widget::SegmentedControl { .. }
            | Widget::Slider { .. }
            | Widget::TextInput { .. }
            | Widget::TextArea { .. }
            | Widget::NumberInput { .. }
            | Widget::DatePicker { .. }
            | Widget::Calendar { .. }
            | Widget::Select { .. }
            | Widget::Combobox { .. }
            | Widget::Tabs { .. }
    )
}

/// Whether the widget takes its text style as a resolved size and weight
/// rather than naming a tier the way a label does.
fn takes_resolved_text(widget: &Widget) -> bool {
    matches!(
        widget,
        Widget::Button { .. } | Widget::Badge { .. } | Widget::Chip { .. }
    )
}

/// A `TextTier` variant by name — never the size it resolves to, so the
/// exported app can re-theme.
fn text_tier(tier: TextTier) -> String {
    format!("TextTier::{}", tier.label())
}

fn button_variant(variant: ButtonVariant) -> &'static str {
    match variant {
        ButtonVariant::Primary => "ButtonVariant::Primary",
        ButtonVariant::Secondary => "ButtonVariant::Secondary",
        ButtonVariant::Ghost => "ButtonVariant::Ghost",
        ButtonVariant::Danger => "ButtonVariant::Danger",
    }
}

fn badge_variant(variant: BadgeVariant) -> &'static str {
    match variant {
        BadgeVariant::Default => "BadgeVariant::Default",
        BadgeVariant::Success => "BadgeVariant::Success",
        BadgeVariant::Warning => "BadgeVariant::Warning",
        BadgeVariant::Error => "BadgeVariant::Error",
    }
}

fn align_items(align: crate::description::AlignItems) -> &'static str {
    use crate::description::AlignItems as A;
    match align {
        A::Stretch => "AlignItems::Stretch",
        A::Start => "AlignItems::Start",
        A::End => "AlignItems::End",
        A::Center => "AlignItems::Center",
    }
}

fn justify_content(justify: crate::description::JustifyContent) -> &'static str {
    use crate::description::JustifyContent as J;
    match justify {
        J::Start => "JustifyContent::Start",
        J::End => "JustifyContent::End",
        J::Center => "JustifyContent::Center",
        J::SpaceBetween => "JustifyContent::SpaceBetween",
        J::SpaceAround => "JustifyContent::SpaceAround",
        J::SpaceEvenly => "JustifyContent::SpaceEvenly",
    }
}

fn flex_wrap(wrap: crate::description::FlexWrap) -> &'static str {
    use crate::description::FlexWrap as W;
    match wrap {
        W::NoWrap => "FlexWrap::NoWrap",
        W::Wrap => "FlexWrap::Wrap",
        W::WrapReverse => "FlexWrap::WrapReverse",
        W::Balance => "FlexWrap::Balance",
        W::BalanceReverse => "FlexWrap::BalanceReverse",
        _ => "FlexWrap::NoWrap",
    }
}

fn dimension(dim: Dimension) -> String {
    match dim {
        Dimension::Auto => "Dimension::Auto".to_string(),
        Dimension::Px(px) => format!("Dimension::Px({})", float(px)),
        Dimension::Percent(pct) => format!("Dimension::Percent({})", float(pct)),
        Dimension::MinContent => "Dimension::MinContent".to_string(),
        Dimension::MaxContent => "Dimension::MaxContent".to_string(),
        Dimension::FitContent => "Dimension::FitContent".to_string(),
        _ => "Dimension::Auto".to_string(),
    }
}

fn margin_stmt(edges: &Edges) -> String {
    let [top, right, bottom, left] = edges.to_array();
    if top == right && right == bottom && bottom == left {
        format!("s = s.margin({});", float(top))
    } else {
        format!(
            "s = s.margin_edges({}, {}, {}, {});",
            float(top),
            float(right),
            float(bottom),
            float(left)
        )
    }
}

fn color_literal_expr(color: lumina::Color) -> String {
    let [r, g, b, a] = color.to_rgba8();
    let rgb = (u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b);
    if a == 255 {
        format!("Color::hex(0x{rgb:06X})")
    } else {
        format!(
            "Color::hex(0x{rgb:06X}).with_alpha({})",
            float(f32::from(a) / 255.0)
        )
    }
}

/// A hex colour literal, as `Color::hex(0x…)`.
fn hex_color_source(value: Option<&ColorValue>) -> Option<String> {
    let color = value?;
    if !color.is_hex() {
        return None;
    }
    let digits = color.0.strip_prefix('#')?;
    match digits.len() {
        6 => u32::from_str_radix(digits, 16)
            .ok()
            .map(|rgb| format!("Color::hex(0x{rgb:06X})")),
        8 => {
            let rgb = u32::from_str_radix(&digits[..6], 16).ok()?;
            let alpha = u32::from_str_radix(&digits[6..], 16).ok()?;
            Some(format!(
                "Color::hex(0x{rgb:06X}).with_alpha({})",
                float(alpha as f32 / 255.0)
            ))
        }
        _ => None,
    }
}

fn table_column(column: &TableColumnDef) -> Expr {
    let mut e = Expr::call(
        "TableColumn::new",
        vec![string(&column.header), num(column.width)],
    );
    if column.sortable {
        e = e.method("sortable", vec![Expr::atom("true")]);
    }
    if column.resizable {
        e = e.method("resizable", vec![Expr::atom("true")]);
    }
    e
}

/// `&["a", "b"]` — the option list the list-shaped widgets take.
fn options_slice(options: &[String]) -> Expr {
    Expr::Slice(options.iter().map(|o| string(o)).collect())
}

/// A `String` argument, for the widgets whose data is owned.
fn owned_string(text: &str) -> Expr {
    Expr::call0(format!("\"{}\".to_string", escape_str(text)))
}

/// A `&str` literal argument.
fn string(text: &str) -> Expr {
    Expr::atom(format!("\"{}\"", escape_str(text)))
}

/// Maps builder [`ImageFit`] to its `lumina::ImageFit` expression.
fn image_fit_expr(fit: Option<ImageFit>) -> &'static str {
    match fit {
        None | Some(ImageFit::Cover) => "ImageFit::Cover",
        Some(ImageFit::Contain) => "ImageFit::Contain",
        Some(ImageFit::Fill) => "ImageFit::Fill",
        Some(ImageFit::ScaleDown) => "ImageFit::ScaleDown",
    }
}

/// Maps builder [`ImageLoopMode`] to its `lumina::LoopMode` expression.
fn image_loop_mode_expr(mode: ImageLoopMode) -> String {
    match mode {
        ImageLoopMode::Loop => "LoopMode::Loop".to_string(),
        ImageLoopMode::PingPong => "LoopMode::PingPong".to_string(),
        ImageLoopMode::Once => "LoopMode::Once".to_string(),
        ImageLoopMode::OnceAndHold => "LoopMode::OnceAndHold".to_string(),
        ImageLoopMode::Repeat(n) => format!("LoopMode::Repeat({n})"),
    }
}

/// Turns an arbitrary asset stem into an uppercase ASCII identifier fragment.
fn sanitize_const_stem(raw: &str) -> String {
    let mut out = String::new();
    let mut last_us = false;
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_uppercase());
            last_us = false;
        } else if !last_us && !out.is_empty() {
            out.push('_');
            last_us = true;
        }
    }
    while out.ends_with('_') {
        out.pop();
    }
    if out.is_empty() {
        "ITEM".to_string()
    } else {
        out
    }
}

/// Normalizes a stored image source path into a safe relative path under `assets/`.
fn normalized_asset_rel_path(source: &str, file_name: &str) -> String {
    let forward = source.replace('\\', "/");
    let stripped = forward.strip_prefix("./").unwrap_or(&forward);
    if let Some(sub) = stripped.strip_prefix("assets/")
        && !sub.is_empty()
        && !sub.contains("..")
        && !sub.starts_with('/')
    {
        return format!("assets/{sub}");
    }
    format!("assets/{file_name}")
}

/// Guarantees unique relative paths under `assets/` when two distinct source
/// files share a basename (e.g. `assets/banner.png` and `assets/banner_2.png`).
fn claim_unique_asset_path(deduper: &mut Deduper, rel_path: &str, ext: Option<&str>) -> String {
    let claimed = deduper.unique(rel_path);
    if claimed == rel_path {
        return claimed;
    }
    if let Some(ext) = ext
        && let Some(stem) = rel_path.strip_suffix(&format!(".{ext}"))
    {
        let mut n = 2u32;
        loop {
            let candidate = format!("{stem}_{n}.{ext}");
            if deduper.unique(&candidate) == candidate {
                return candidate;
            }
            n += 1;
        }
    }
    claimed
}

/// The glyph an icon name stands in for when not in any registered icon set.
fn glyph(name: &str) -> String {
    let ch = name.chars().next().unwrap_or('\u{2022}');
    // `escape_default` covers the quote and backslash and writes anything
    // outside printable ASCII as `\u{..}`, keeping the literal ASCII-only.
    format!("'{}'", ch.escape_default())
}

fn num(value: f32) -> Expr {
    Expr::atom(float(value))
}

/// A float as Rust source, always with a decimal point so `1` reads as `1.0`.
fn float(value: f32) -> String {
    if value == value.trunc() && value.is_finite() {
        format!("{value:.1}")
    } else {
        value.to_string()
    }
}

fn float64(value: f64) -> String {
    if value == value.trunc() && value.is_finite() {
        format!("{value:.1}")
    } else {
        value.to_string()
    }
}

fn lower_validation_rule(rule: &ValidationRule) -> Expr {
    let msg = string(&rule.message);
    match &rule.rule {
        ValidationType::Required => Expr::call("FieldRule::required", vec![msg]),
        ValidationType::MinLength { min } => Expr::call(
            "FieldRule::min_length",
            vec![Expr::atom(min.to_string()), msg],
        ),
        ValidationType::MaxLength { max } => Expr::call(
            "FieldRule::max_length",
            vec![Expr::atom(max.to_string()), msg],
        ),
        ValidationType::Pattern { pattern } => {
            Expr::call("FieldRule::pattern", vec![string(pattern), msg])
        }
        ValidationType::Email => Expr::call("FieldRule::email", vec![msg]),
        ValidationType::Url => Expr::call("FieldRule::url", vec![msg]),
        ValidationType::Range { min, max } => Expr::call(
            "FieldRule::range",
            vec![Expr::atom(float64(*min)), Expr::atom(float64(*max)), msg],
        ),
    }
}

/// The stand-in for a widget whose content the description cannot yet carry
/// into a crate: an image with no asset pipeline behind it, an icon name with
/// no icon set to resolve it, or a custom widget with no type to instantiate
/// (design §8). It keeps the node's place in the layout and names what is
/// missing, which is what the canvas shows too — the `ui.rs` header tells the
/// reader to expect it.
fn not_yet_exportable(kind: &str, detail: &str) -> Expr {
    let text = if detail.is_empty() {
        kind.to_string()
    } else {
        format!("{kind}: {detail}")
    };
    Expr::call0("panel").method(
        "build",
        vec![Expr::Vector(vec![
            Expr::call("label", vec![string(&text)]).method0("build"),
        ])],
    )
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::description::{EventAction, Project, Screen};
    use crate::export::idents::IdentMap;

    /// Lowers a one-screen project whose root holds `children`, returning the
    /// rendered body and the `UiState` fields it claimed.
    fn lower(children: Vec<WidgetNode>) -> (String, Vec<UiField>) {
        let mut project = Project::new("T");
        let mut screen = Screen::start("Home");
        screen.root.children = children;
        project.screens = vec![screen];
        let idents = IdentMap::build(&project);
        let transitions = TransitionPlan::build(&project, &idents);
        let empty_custom = crate::custom_widgets::CustomWidgetRegistry::new();
        let mut lowerer = Lowerer::new(
            &project,
            &idents,
            &transitions,
            &empty_custom,
            #[cfg(not(target_arch = "wasm32"))]
            None,
        );
        let tree = lowerer
            .screen(0, &project.screens[0], &OverlayPlan::default())
            .expect("the fixture lowers");
        (tree.view.render(4), lowerer.fields().to_vec())
    }

    fn node_named(name: &str, widget: Widget) -> WidgetNode {
        let mut node = WidgetNode::new(widget);
        node.name = Some(name.to_string());
        node
    }

    #[test]
    fn a_label_names_its_tier_rather_than_the_size_it_resolves_to() {
        let mut node = WidgetNode::new(Widget::Label {
            text: "Hello".to_string(),
        });
        node.style.text_tier = Some(TextTier::Subtitle);
        let (body, _) = lower(vec![node]);
        assert!(
            body.contains("label(\"Hello\").tier(TextTier::Subtitle).build()"),
            "{body}"
        );
        // The Frosted subtitle resolves to 18px; a number here would not
        // survive the exported app being re-themed.
        assert!(!body.contains("18"), "{body}");
    }

    #[test]
    fn a_control_resolves_its_tier_through_the_theme_once() {
        let mut node = WidgetNode::new(Widget::Button {
            text: "Save".to_string(),
            variant: ButtonVariant::Primary,
            icon: None,
        });
        node.style.text_tier = Some(TextTier::Control);
        let (body, _) = lower(vec![node]);
        assert!(
            body.contains("let ts = theme.text_style(TextTier::Control);"),
            "{body}"
        );
        assert!(body.contains(".font_size(ts.size)"), "{body}");
        assert!(body.contains(".font_weight(ts.weight)"), "{body}");
    }

    #[test]
    fn a_size_override_keeps_the_tier_for_a_label_and_replaces_it_for_a_control() {
        let mut text = WidgetNode::new(Widget::Label {
            text: "T".to_string(),
        });
        text.style.text_tier = Some(TextTier::Title);
        text.style.font_size = Some(40.0);
        let mut control = WidgetNode::new(Widget::Badge {
            text: "B".to_string(),
            variant: BadgeVariant::Default,
        });
        control.style.text_tier = Some(TextTier::Title);
        control.style.font_size = Some(40.0);

        let (body, _) = lower(vec![text, control]);
        assert!(
            body.contains("label(\"T\").tier(TextTier::Title).font_size(40.0).build()"),
            "{body}"
        );
        // The control takes the override for its size and the tier for the
        // weight the designer never touched.
        assert!(body.contains(".font_size(40.0)\n"), "{body}");
        assert!(body.contains(".font_weight(ts.weight)"), "{body}");
    }

    #[test]
    fn a_gap_on_the_scale_emits_its_step_and_one_off_it_stays_a_measure() {
        let stepped = WidgetNode::new(Widget::VStack { gap: Some(16.0) });
        let measured = WidgetNode::new(Widget::HStack { gap: Some(13.0) });
        let (body, _) = lower(vec![stepped, measured]);
        assert!(
            body.contains("vstack(vec![]).gap(Space::Lg).build()"),
            "{body}"
        );
        assert!(
            body.contains("hstack(vec![]).gap(Space::Px(13.0)).build()"),
            "{body}"
        );
    }

    #[test]
    fn a_stateful_widget_claims_a_field_named_for_its_screen_and_node() {
        let (body, fields) = lower(vec![
            node_named(
                "Dark Mode",
                Widget::Toggle {
                    label: "Dark".to_string(),
                    on: true,
                },
            ),
            WidgetNode::new(Widget::Toggle {
                label: "Other".to_string(),
                on: false,
            }),
        ]);
        assert_eq!(
            fields
                .iter()
                .map(|f| (f.name.as_str(), f.ty.as_str(), f.init.as_str()))
                .collect::<Vec<_>>(),
            vec![
                ("home_dark_mode", "Signal<bool>", "Signal::new(true)"),
                ("home_toggle", "Signal<bool>", "Signal::new(false)"),
            ]
        );
        assert!(
            body.contains("toggle(&state.ui.home_dark_mode, \"Dark\")"),
            "{body}"
        );
    }

    #[test]
    fn a_select_claims_both_the_selection_and_the_open_flag() {
        let (_, fields) = lower(vec![node_named(
            "Region",
            Widget::Select {
                options: vec!["EU".to_string()],
                selected: None,
                placeholder: String::new(),
            },
        )]);
        assert_eq!(
            fields.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(),
            vec!["home_region", "home_region_open"]
        );
    }

    #[test]
    fn an_empty_style_emits_no_closure_and_a_none_field_emits_nothing() {
        let bare = WidgetNode::new(Widget::Label {
            text: "A".to_string(),
        });
        let mut one = WidgetNode::new(Widget::Label {
            text: "B".to_string(),
        });
        one.style.corner_radius = Some(4.0);

        let (body, _) = lower(vec![bare, one]);
        assert!(body.contains("label(\"A\").build(),"), "{body}");
        // Only the field that was set appears; every other stays the theme's.
        let closure = body
            .split_once("label(\"B\")")
            .and_then(|(_, rest)| rest.split_once("})"))
            .map(|(closure, _)| closure)
            .expect("the styled label carries a closure");
        assert!(
            closure.contains("s = s.corner_radius(Radius::Sm);"),
            "{closure}"
        );
        assert_eq!(closure.matches("s = s.").count(), 1, "{closure}");
    }

    #[test]
    fn padding_and_radius_on_the_scale_emit_steps_and_off_it_stay_measures() {
        let mut stepped = WidgetNode::new(Widget::Label {
            text: "A".to_string(),
        });
        stepped.style.padding = Some(Edges::Uniform(16.0));
        stepped.style.corner_radius = Some(9999.0);
        let mut measured = WidgetNode::new(Widget::Label {
            text: "B".to_string(),
        });
        measured.style.padding = Some(Edges::Individual {
            top: 4.0,
            right: 16.0,
            bottom: 4.0,
            left: 13.0,
        });
        measured.style.corner_radius = Some(10.0);

        let (body, _) = lower(vec![stepped, measured]);
        assert!(body.contains("s = s.padding(Space::Lg);"), "{body}");
        assert!(
            body.contains("s = s.corner_radius(Radius::Full);"),
            "{body}"
        );
        assert!(
            body.contains("s = s.padding_edges(Space::Sm, Space::Lg, Space::Sm, Space::Px(13.0));"),
            "{body}"
        );
        assert!(
            body.contains("s = s.corner_radius(Radius::Px(10.0));"),
            "{body}"
        );
    }

    #[test]
    fn a_disabled_control_uses_its_own_state_and_anything_else_is_dimmed() {
        let mut control = WidgetNode::new(Widget::Button {
            text: "Go".to_string(),
            variant: ButtonVariant::Primary,
            icon: None,
        });
        control.style.disabled = Some(true);
        let mut container = WidgetNode::new(Widget::ZStack);
        container.style.disabled = Some(true);

        let (body, _) = lower(vec![control, container]);
        assert!(body.contains(".disabled(true)"), "{body}");
        assert!(body.contains("s = s.inert();"), "{body}");
        assert!(
            body.contains("let dimmed = s.subtree_opacity * 0.5;"),
            "{body}"
        );
    }

    #[test]
    fn a_colour_token_resolves_through_the_active_theme() {
        let mut node = WidgetNode::new(Widget::VStack { gap: None });
        node.style.background = Some(ColorValue::token("surface"));
        node.style.border_width = Some(Edges::Uniform(1.0));
        node.style.border_color = Some(ColorValue::token("border").into());
        node.style.tokens.padding = Some("lg".to_string());
        node.style.tokens.corner_radius = Some("md".to_string());
        node.style.tokens.opacity = Some("muted".to_string());
        node.style.shadow = Some(crate::description::ShadowToken::Sm);
        let (body, _) = lower(vec![node]);
        assert!(
            body.contains("s = s.background(theme.colors().surface);"),
            "{body}"
        );
        assert!(
            body.contains("s = s.border(1.0, theme.colors().border);"),
            "{body}"
        );
        assert!(body.contains("s = s.padding(Space::Lg);"), "{body}");
        assert!(body.contains("s = s.corner_radius(Radius::Md);"), "{body}");
        assert!(
            body.contains("s = s.subtree_opacity(TOKEN_OPACITY_MUTED);"),
            "{body}"
        );
        assert!(
            body.contains("let shadow = theme.shadow_preset(ShadowLevel::Sm);"),
            "{body}"
        );
    }

    #[test]
    fn custom_project_tokens_and_palette_refs_emit_token_constants() {
        let mut project = Project::new("CustomTokens");
        project.tokens.set_spacing("card-pad", 20.0);
        project.tokens.set_radius("surface-radius", 14.0);
        project.tokens.set_opacity("veil", 0.4);
        crate::tokens::mutate_project_theme_doc(
            &mut project,
            crate::theme_editor::ThemePole::Light,
            |doc, _| {
                doc.set_palette_entry("brand_gold", lumina::Color::hex(0xD97706));
            },
        )
        .expect("theme doc edit");

        let mut card = WidgetNode::new(Widget::VStack { gap: None });
        card.style.background = Some(ColorValue::token("$brand_gold"));
        card.style.tokens.padding = Some("card-pad".to_string());
        card.style.tokens.gap = Some("card-pad".to_string());
        card.style.tokens.corner_radius = Some("surface-radius".to_string());
        card.style.tokens.opacity = Some("veil".to_string());
        card.style.shadow = Some(crate::description::ShadowToken::Md);
        project.screens[0].root.children.push(card);

        let generated = crate::export::generate(&project).expect("export project");
        let ui_rs = &generated.ui_rs;
        assert!(
            ui_rs.contains("use lumina_ui::theme::ShadowLevel;"),
            "{ui_rs}"
        );
        assert!(
            ui_rs.contains("const TOKEN_COLOR_BRAND_GOLD: Color = Color::hex(0xD97706);"),
            "{ui_rs}"
        );
        assert!(
            ui_rs.contains("const TOKEN_SPACE_CARD_PAD: f32 = 20.0;"),
            "{ui_rs}"
        );
        assert!(
            ui_rs.contains("const TOKEN_RADIUS_SURFACE_RADIUS: f32 = 14.0;"),
            "{ui_rs}"
        );
        assert!(
            ui_rs.contains("const TOKEN_OPACITY_VEIL: f32 = 0.4;"),
            "{ui_rs}"
        );
        assert!(
            ui_rs.contains("let shadow = theme.shadow_preset(ShadowLevel::Md);"),
            "{ui_rs}"
        );
    }

    #[test]
    fn per_edge_borders_export_cleanly_on_style_and_material() {
        use crate::description::{BorderColors, MaterialPreset, MaterialRef};

        let mut left_only = WidgetNode::new(Widget::VStack { gap: None });
        left_only.style.border_width = Some(Edges::Individual {
            top: 0.0,
            right: 0.0,
            bottom: 0.0,
            left: 5.0,
        });
        left_only.style.border_color = Some(BorderColors::Individual {
            top: None,
            right: None,
            bottom: None,
            left: Some(ColorValue::hex("#3B82F6")),
        });
        let (body, _) = lower(vec![left_only]);
        assert!(
            body.contains("s = s.border(0.0, Color::TRANSPARENT);"),
            "{body}"
        );
        assert!(
            body.contains("s = s.border_left(5.0, Color::hex(0x3B82F6));"),
            "{body}"
        );
        assert!(!body.contains("border_top"), "{body}");

        let mut four_edge = WidgetNode::new(Widget::VStack { gap: None });
        four_edge.style.material = Some(MaterialRef::Preset(MaterialPreset::ElevatedCard));
        four_edge.style.border_width = Some(Edges::Individual {
            top: 1.0,
            right: 1.0,
            bottom: 1.0,
            left: 5.0,
        });
        four_edge.style.border_color = Some(BorderColors::Individual {
            top: Some(ColorValue::hex("#D0D0D8")),
            right: Some(ColorValue::hex("#D0D0D8")),
            bottom: Some(ColorValue::hex("#D0D0D8")),
            left: Some(ColorValue::hex("#3B82F6")),
        });
        let (body_mat, _) = lower(vec![four_edge]);
        assert!(
            body_mat.contains(".border_top(1.0, Color::hex(0xD0D0D8))"),
            "{body_mat}"
        );
        assert!(
            body_mat.contains(".border_left(5.0, Color::hex(0x3B82F6))"),
            "{body_mat}"
        );
    }

    #[test]
    fn a_hidden_node_and_its_children_export_nothing() {
        let mut hidden = WidgetNode::new(Widget::VStack { gap: None });
        hidden.hidden = true;
        hidden.children.push(node_named(
            "Buried",
            Widget::Toggle {
                label: "x".to_string(),
                on: false,
            },
        ));
        let (body, fields) = lower(vec![
            hidden,
            WidgetNode::new(Widget::Label {
                text: "Shown".to_string(),
            }),
        ]);
        assert_eq!(
            body,
            "vstack(vec![label(\"Shown\").build()]).gap(Space::Md).build()"
        );
        assert!(fields.is_empty(), "{fields:?}");
    }

    #[test]
    fn an_event_the_widget_cannot_carry_stops_the_export() {
        let mut node = WidgetNode::new(Widget::TextArea {
            placeholder: String::new(),
            value: String::new(),
            rows: None,
            spellcheck: false,
        });
        node.events
            .insert("on_submit".to_string(), EventAction::handler("Sent"));

        let mut project = Project::new("T");
        let mut screen = Screen::start("Home");
        screen.root.children = vec![node];
        project.screens = vec![screen];
        let idents = IdentMap::build(&project);
        let transitions = TransitionPlan::build(&project, &idents);
        let empty_custom = crate::custom_widgets::CustomWidgetRegistry::new();
        let err = Lowerer::new(
            &project,
            &idents,
            &transitions,
            &empty_custom,
            #[cfg(not(target_arch = "wasm32"))]
            None,
        )
        .screen(0, &project.screens[0], &OverlayPlan::default())
        .unwrap_err();
        assert!(
            matches!(&err, ExportError::UnsupportedEvent { source_screen, event_name, widget }
                if source_screen == "Home" && event_name == "on_submit" && widget == "TextArea"),
            "expected UnsupportedEvent with context, got {err:?}"
        );
    }

    #[test]
    fn a_checkbox_writes_its_own_signal_before_it_calls_the_handler() {
        let mut node = node_named(
            "Agree",
            Widget::Checkbox {
                label: "I agree".to_string(),
                checked: false,
            },
        );
        node.events
            .insert("on_change".to_string(), EventAction::handler("Agreed"));
        let (body, _) = lower(vec![node]);
        let flip = body
            .find("sig.update(|v| *v = !*v);")
            .expect("the flip is wired");
        let call = body
            .find("crate::app::agreed(&state)")
            .expect("the handler runs");
        assert!(flip < call, "the handler must see the new value: {body}");
    }

    #[test]
    fn scroll_view_padding_lowers_to_content_padding_not_outer_with_style() {
        use crate::description::{Edges, ResponsiveOverride, ResponsiveSizeClass};

        let uniform = WidgetNode::new(Widget::ScrollView)
            .with_name("Feed")
            .with_style(NodeStyle {
                padding: Some(Edges::Uniform(24.0)),
                ..Default::default()
            })
            .with_child(WidgetNode::new(Widget::Label { text: "Row".into() }));
        let (body, uniform_fields) = lower(vec![uniform]);
        assert!(
            uniform_fields.is_empty(),
            "self-managed ScrollView must not claim a UiState field: {uniform_fields:?}"
        );
        assert!(
            !body.contains(".scroll(") && !body.contains(".key_prefix("),
            "single self-managed ScrollView should not emit .scroll() or .key_prefix(): {body}"
        );
        assert!(
            body.contains(".content_padding(Space::Xl)"),
            "uniform ScrollView padding must use content_padding: {body}"
        );
        assert!(
            !body.contains("s.padding(") && !body.contains("s.padding_edges("),
            "ScrollView padding must never leak onto outer with_style: {body}"
        );

        let responsive = WidgetNode::new(Widget::ScrollView)
            .with_name("Body")
            .with_style(NodeStyle {
                padding: Some(Edges::Individual {
                    top: 8.0,
                    right: 24.0,
                    bottom: 24.0,
                    left: 24.0,
                }),
                ..Default::default()
            })
            .with_responsive(
                ResponsiveSizeClass::Compact,
                ResponsiveOverride {
                    style: NodeStyle {
                        padding: Some(Edges::Individual {
                            top: 8.0,
                            right: 16.0,
                            bottom: 16.0,
                            left: 16.0,
                        }),
                        ..Default::default()
                    },
                    ..Default::default()
                },
            )
            .with_child(WidgetNode::new(Widget::Label {
                text: "Card".into(),
            }));
        let (resp_body, fields) = lower(vec![responsive]);
        assert!(
            fields.is_empty(),
            "responsive ScrollView must not claim a UiState ScrollState field: {fields:?}"
        );
        assert!(
            !resp_body.contains(".scroll("),
            "responsive self-managed ScrollView must not emit .scroll(): {resp_body}"
        );
        assert!(
            resp_body
                .contains(".content_padding_edges(Space::Md, Space::Xl, Space::Xl, Space::Xl)"),
            "base ScrollView per-edge padding must lower to content_padding_edges: {resp_body}"
        );
        assert!(
            resp_body
                .contains(".content_padding_edges(Space::Md, Space::Lg, Space::Lg, Space::Lg)"),
            "Compact override must lower to compact content_padding_edges: {resp_body}"
        );
        assert!(
            !resp_body.contains("s.padding(") && !resp_body.contains("s.padding_edges("),
            "responsive ScrollView padding must not leak onto outer with_style: {resp_body}"
        );

        // Conditional sibling ScrollViews emit explicit .key_prefix(...) so
        // positional auto-keys never shift when toggling breakpoints.
        let cond_sidebar = WidgetNode::new(Widget::ScrollView)
            .with_name("Sidebar")
            .with_responsive(
                ResponsiveSizeClass::Compact,
                ResponsiveOverride {
                    hidden: Some(true),
                    ..Default::default()
                },
            )
            .with_child(WidgetNode::new(Widget::Label { text: "Nav".into() }));
        let main_feed = WidgetNode::new(Widget::ScrollView)
            .with_name("Feed")
            .with_child(WidgetNode::new(Widget::Label {
                text: "Body".into(),
            }));
        let (cond_body, cond_fields) = lower(vec![cond_sidebar, main_feed]);
        assert!(
            cond_fields.is_empty(),
            "conditional sibling ScrollViews should still stay self-managed: {cond_fields:?}"
        );
        assert!(
            cond_body.contains(".key_prefix(\"sidebar\")")
                && cond_body.contains(".key_prefix(\"feed\")"),
            "conditional sibling ScrollViews must emit disambiguating key_prefix: {cond_body}"
        );
    }

    #[test]
    fn rtl_direction_and_logical_edges_codegen_and_json_compat() {
        use crate::description::{BorderColors, ColorValue, LayoutDirection};

        // 1. JSON backward compatibility: projects saved before RTL support lack
        //    `direction` and `logical_edges` and deserialize cleanly to defaults.
        let base_proj = Project::new("LegacyApp");
        let base_json = serde_json::to_string(&base_proj).expect("serialize");
        assert!(
            !base_json.contains("\"direction\""),
            "default project JSON must omit direction: {base_json}"
        );
        assert!(
            !base_json.contains("logical_edges"),
            "default project JSON must omit logical_edges: {base_json}"
        );
        let decoded: Project = serde_json::from_str(&base_json).expect("deserialize");
        assert_eq!(decoded.direction, None);
        assert!(!decoded.export.logical_edges);

        // 2. Round-trip with Project::direction, NodeStyle::direction, and logical_edges.
        let mut proj = Project::new("RtlApp");
        proj.direction = Some(LayoutDirection::Rtl);
        proj.export.logical_edges = true;
        let card = WidgetNode::new(Widget::HStack { gap: Some(8.0) })
            .with_style(NodeStyle {
                direction: Some(LayoutDirection::Rtl),
                padding: Some(Edges::Individual {
                    top: 8.0,
                    right: 12.0,
                    bottom: 8.0,
                    left: 20.0,
                }),
                margin: Some(Edges::Individual {
                    top: 4.0,
                    right: 6.0,
                    bottom: 4.0,
                    left: 16.0,
                }),
                border_width: Some(Edges::Individual {
                    top: 0.0,
                    right: 0.0,
                    bottom: 0.0,
                    left: 3.0,
                }),
                border_color: Some(BorderColors::Uniform(ColorValue::hex("#3B82F6"))),
                ..Default::default()
            })
            .with_child(WidgetNode::new(Widget::Label {
                text: "Hello".into(),
            }));
        proj.screens[0].root.children.push(card);

        let rtl_json = serde_json::to_string(&proj).expect("serialize rtl");
        let round_trip: Project = serde_json::from_str(&rtl_json).expect("deserialize rtl");
        assert_eq!(round_trip, proj);

        // 3. Exported Rust code includes AppBuilder::direction, with_direction,
        //    Style::direction, and logical inline edge setters.
        let generated = crate::export::generate(&proj).expect("generate rtl crate");
        assert!(
            generated.main_rs.contains(".direction(Direction::Rtl)"),
            "main.rs should emit AppBuilder::direction: {}",
            generated.main_rs
        );
        assert!(
            generated.ui_rs.contains("with_direction(Direction::Rtl"),
            "ui.rs should wrap RTL container in with_direction: {}",
            generated.ui_rs
        );
        assert!(
            generated.ui_rs.contains("s = s.direction(Direction::Rtl);"),
            "ui.rs should emit Style::direction: {}",
            generated.ui_rs
        );
        assert!(
            generated.ui_rs.contains("padding_inline_start")
                && generated.ui_rs.contains("padding_inline_end")
                && generated.ui_rs.contains("margin_inline_start")
                && generated.ui_rs.contains("margin_inline_end")
                && generated.ui_rs.contains("border_inline_start"),
            "ui.rs with logical_edges should emit inline logical edge setters: {}",
            generated.ui_rs
        );
    }

    #[test]
    fn text_tracking_monospace_and_tabular_nums_roundtrip_and_codegen() {
        let base_json = serde_json::to_string(&Project::new("Plain")).expect("serialize plain");
        assert!(!base_json.contains("letter_spacing"));
        assert!(!base_json.contains("monospace"));
        assert!(!base_json.contains("tabular_nums"));

        let mut proj = Project::new("TypographyExport");
        let lbl = WidgetNode::new(Widget::Label {
            text: "012345".into(),
        })
        .with_style(NodeStyle {
            letter_spacing: Some(1.5),
            monospace: Some(true),
            tabular_nums: Some(true),
            ..Default::default()
        });
        let rich = WidgetNode::new(Widget::RichLabel {
            text: "Tracked **rich** 0123".into(),
        })
        .with_style(NodeStyle {
            letter_spacing: Some(0.75),
            monospace: Some(true),
            tabular_nums: Some(true),
            ..Default::default()
        });
        let input = WidgetNode::new(Widget::TextInput {
            placeholder: "API key".into(),
            value: String::new(),
            spellcheck: false,
            password: false,
            reveal_toggle: false,
            clearable: false,
            leading_icon: None,
        })
        .with_style(NodeStyle {
            monospace: Some(true),
            ..Default::default()
        });
        let area = WidgetNode::new(Widget::TextArea {
            placeholder: "Code".into(),
            value: String::new(),
            rows: Some(4),
            spellcheck: false,
        })
        .with_style(NodeStyle {
            monospace: Some(true),
            ..Default::default()
        });
        proj.screens[0]
            .root
            .children
            .extend([lbl, rich, input, area]);

        let json = serde_json::to_string(&proj).expect("serialize");
        let decoded: Project = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(decoded, proj);

        let generated = crate::export::generate(&proj).expect("generate crate");
        assert!(
            generated.ui_rs.contains(".letter_spacing(1.5)"),
            "Label codegen missing .letter_spacing(1.5):\n{}",
            generated.ui_rs
        );
        assert!(
            generated.ui_rs.contains(".letter_spacing(0.75)"),
            "RichLabel codegen missing .letter_spacing(0.75):\n{}",
            generated.ui_rs
        );
        assert!(
            generated.ui_rs.matches(".monospace()").count() >= 4,
            "Expected .monospace() on Label, RichLabel, TextInput, TextArea:\n{}",
            generated.ui_rs
        );
        assert!(
            generated.ui_rs.matches(".tabular_nums()").count() >= 2,
            "Expected .tabular_nums() on Label and RichLabel:\n{}",
            generated.ui_rs
        );
    }

    #[test]
    fn spellcheck_and_font_variations_roundtrip_and_codegen() {
        let mut proj = Project::new("VarSpell");
        let default_json = serde_json::to_string(&proj).expect("serialize default");
        assert!(!default_json.contains("spellcheck"));
        assert!(!default_json.contains("font_variations"));

        let mut vars = std::collections::BTreeMap::new();
        vars.insert("wght".to_string(), 560.0);
        vars.insert("wdth".to_string(), 90.0);

        let lbl = WidgetNode::new(Widget::Label {
            text: "Display".into(),
        })
        .with_style(NodeStyle {
            font_variations: Some(vars.clone()),
            ..Default::default()
        });
        let input = WidgetNode::new(Widget::TextInput {
            placeholder: "Subject".into(),
            value: String::new(),
            spellcheck: true,
            password: false,
            reveal_toggle: false,
            clearable: false,
            leading_icon: None,
        })
        .with_style(NodeStyle {
            font_variations: Some(std::collections::BTreeMap::from([(
                "GRAD".to_string(),
                25.0,
            )])),
            ..Default::default()
        });
        let area = WidgetNode::new(Widget::TextArea {
            placeholder: "Message".into(),
            value: String::new(),
            rows: Some(4),
            spellcheck: true,
        });
        proj.screens[0].root.children.extend([lbl, input, area]);

        let json = serde_json::to_string(&proj).expect("serialize");
        let decoded: Project = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(decoded, proj);

        let generated = crate::export::generate(&proj).expect("generate crate");
        assert!(
            generated
                .ui_rs
                .contains(".font_variations(FontVariations::new().width(90.0).weight(560.0))"),
            "Label missing fluent FontVariations codegen:\n{}",
            generated.ui_rs
        );
        assert!(
            generated
                .ui_rs
                .contains(".font_variations(FontVariations::new().grade(25.0))"),
            "TextInput missing fluent FontVariations codegen:\n{}",
            generated.ui_rs
        );
        assert_eq!(
            generated.ui_rs.matches(".spellcheck(true)").count(),
            2,
            "Expected .spellcheck(true) on TextInput and TextArea:\n{}",
            generated.ui_rs
        );
    }

    #[test]
    fn text_uses_ident_ignores_literals_fields_paths_and_substrings() {
        assert!(text_uses_ident("state.ui.search", "state"));
        assert!(text_uses_ident("&state", "state"));
        assert!(text_uses_ident("format!(\"x.{}\", task.id)", "task"));
        assert!(!text_uses_ident("label(\"Enter state\")", "state"));
        assert!(!text_uses_ident("item.state", "state"));
        assert!(!text_uses_ident("Screen::state", "state"));
        assert!(!text_uses_ident("my_state.value", "state"));
        assert!(!text_uses_ident("'s'", "s"));
    }

    #[test]
    fn build_repeater_key_format_inlines_bare_idents_and_composes_nested() {
        assert_eq!(
            build_repeater_key_format(&[], "tasks.task", "task.id", 0, 1),
            "format!(\"tasks.task.{}\", task.id)"
        );
        assert_eq!(
            build_repeater_key_format(&[], "main.chart", "idx", 0, 1),
            "format!(\"main.chart.{idx}\")"
        );
        assert_eq!(
            build_repeater_key_format(&[], "main.row", "row.id", 1, 2),
            "format!(\"main.row.{}-1\", row.id)"
        );
        let stack = vec![RepeaterFrame {
            item_var: "group".to_string(),
            prefix: "main.group".to_string(),
            key_expr: "group.id".to_string(),
        }];
        assert_eq!(
            build_repeater_key_format(&stack, "item", "item.id", 0, 1),
            "format!(\"main.group.{}.item.{}\", group.id, item.id)"
        );
        assert_eq!(
            build_repeater_key_format(&stack, "item", "idx", 0, 1),
            "format!(\"main.group.{}.item.{idx}\", group.id)"
        );
    }

    #[test]
    fn validated_form_inputs_and_controls_emit_pre_build_a11y_labels() {
        use crate::description::{ValidationRule, ValidationType};

        let mut proj = Project::new("A11yFormExport");
        let req = || {
            vec![ValidationRule::with_default_message(
                ValidationType::Required,
            )]
        };

        let email = WidgetNode::new(Widget::TextInput {
            placeholder: "you@example.com".into(),
            value: String::new(),
            spellcheck: false,
            password: false,
            reveal_toggle: false,
            clearable: false,
            leading_icon: None,
        })
        .with_a11y_label("Email address")
        .with_validation(req());

        let bio = WidgetNode::new(Widget::TextArea {
            placeholder: "Tell us about yourself".into(),
            value: String::new(),
            rows: Some(4),
            spellcheck: false,
        })
        .with_a11y_label("Biography")
        .with_validation(req());

        let port = WidgetNode::new(Widget::NumberInput {
            value: 8080.0,
            min: Some(1.0),
            max: Some(65535.0),
            step: Some(1.0),
            precision: Some(0),
        })
        .with_a11y_label("Listen port")
        .with_validation(req());

        let region = WidgetNode::new(Widget::Select {
            options: vec!["US East".into(), "EU West".into()],
            selected: None,
            placeholder: "Choose region".into(),
        })
        .with_a11y_label("Deploy region")
        .with_validation(req());

        let volume = WidgetNode::new(Widget::Slider {
            min: 0.0,
            max: 100.0,
            value: 50.0,
            step: Some(5.0),
        })
        .with_a11y_label("Alert volume");

        let plan = WidgetNode::new(Widget::RadioGroup {
            options: vec!["Free".into(), "Pro".into()],
            selected: 0,
        })
        .with_a11y_label("Billing plan");

        let tabs_node = WidgetNode::new(Widget::Tabs {
            labels: vec!["Overview".into(), "Activity".into()],
            active: 0,
        })
        .with_a11y_label("Account sections");

        let toggle_node = WidgetNode::new(Widget::Toggle {
            label: String::new(),
            on: true,
        })
        .with_a11y_label("Auto-update");

        let checkbox_node = WidgetNode::new(Widget::Checkbox {
            label: String::new(),
            checked: false,
        })
        .with_a11y_label("Accept terms");

        let panel_node =
            WidgetNode::new(Widget::Panel { glass: None }).with_a11y_label("Summary card");

        proj.screens[0].root.children.extend([
            email,
            bio,
            port,
            region,
            volume,
            plan,
            tabs_node,
            toggle_node,
            checkbox_node,
            panel_node,
        ]);

        let generated = crate::export::generate(&proj).expect("generate crate");
        assert!(
            generated
                .cargo_toml
                .contains("lumina-ui = { version = \"0.4.4\""),
            "exported Cargo.toml must require lumina-ui >= 0.4.4:\n{}",
            generated.cargo_toml
        );

        let ui = &generated.ui_rs;
        for name in [
            "Email address",
            "Biography",
            "Listen port",
            "Deploy region",
            "Alert volume",
            "Billing plan",
            "Account sections",
        ] {
            let needle = format!(".label(\"{name}\")");
            assert!(
                ui.contains(&needle),
                "expected pre-.build() {needle} in ui.rs:\n{ui}"
            );
            assert!(
                !ui.contains(&format!(".build(){needle}")),
                "{needle} must be emitted before .build(), not after:\n{ui}"
            );
            assert_eq!(
                ui.matches(&needle).count(),
                1,
                "{needle} must not be duplicated after .build():\n{ui}"
            );
        }

        for name in ["Auto-update", "Accept terms"] {
            let needle = format!(".a11y_label(\"{name}\")");
            assert!(
                ui.contains(&needle),
                "expected pre-.build() {needle} in ui.rs:\n{ui}"
            );
            assert!(
                !ui.contains(&format!(".label(\"{name}\")")),
                "Toggle/Checkbox must use .a11y_label(\"{name}\") without post-.build() .label:\n{ui}"
            );
        }

        // Non-form containers still receive post-.build() .label(...) from apply_accessibility.
        assert!(
            ui.contains(".label(\"Summary card\")"),
            "Panel should still receive post-.build() .label:\n{ui}"
        );
    }
}
