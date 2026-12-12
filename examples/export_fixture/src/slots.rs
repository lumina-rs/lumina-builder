//! Custom widget slots - scaffolded once, yours to edit.
//!
//! Lumina Builder generates this file on the first export containing custom
//! widget slots and never overwrites it. Implement each slot function below to
//! return your custom `View`.

use lumina_ui::prelude::*;

use crate::app::AppState;

/// Renders the `SparkLine` slot.
pub fn spark_line(_state: &AppState) -> View {
    panel().build(vec![label("SparkLine").build()])
}
