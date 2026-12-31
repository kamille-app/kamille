//! Local task labels and filters. The writer middleware authenticates the exact request.
//! PostgreSQL claims the operation and serializes Todoist ownership checks,
//! task changes and mobile receipts in one statement.

pub(crate) fn color_valid(color: &str) -> bool {
    matches!(
        color,
        "berry_red"
            | "red"
            | "orange"
            | "yellow"
            | "olive_green"
            | "lime_green"
            | "green"
            | "mint_green"
            | "teal"
            | "sky_blue"
            | "light_blue"
            | "blue"
            | "grape"
            | "violet"
            | "lavender"
            | "magenta"
            | "salmon"
            | "charcoal"
            | "grey"
            | "taupe"
    )
}
