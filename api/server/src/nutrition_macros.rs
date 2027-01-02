//! The five numbers of the targets of a plan and of a recipe.
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::FromRow;

// Stored targets and recipe totals use the same five quantities, with different
// names on the wire. Do not pass through extra keys from the stored JSON.
#[derive(Deserialize, Serialize, FromRow)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Macros {
    pub(crate) calories_kcal: f64,
    #[serde(rename(deserialize = "proteinG"))]
    pub(crate) protein_grams: f64,
    #[serde(rename(deserialize = "carbsG"))]
    pub(crate) carbs_grams: f64,
    #[serde(rename(deserialize = "fatG"))]
    pub(crate) fat_grams: f64,
    #[serde(rename(deserialize = "fiberG"))]
    pub(crate) fiber_grams: f64,
}

impl Macros {
    pub(crate) fn targets(value: Value) -> Option<Self> {
        if !value.is_object() {
            return None;
        }
        serde_json::from_value(value).ok()
    }

    pub(crate) fn same_targets(&self, proposed: &Self) -> bool {
        self.calories_kcal == proposed.calories_kcal
            && (self.protein_grams - proposed.protein_grams).abs() < 0.05
            && (self.carbs_grams - proposed.carbs_grams).abs() < 0.05
            && (self.fat_grams - proposed.fat_grams).abs() < 0.05
            && (self.fiber_grams - proposed.fiber_grams).abs() < 0.05
    }

    pub(crate) fn web(&self) -> Value {
        json!({
            "caloriesKcal": self.calories_kcal, "proteinG": self.protein_grams,
            "carbsG": self.carbs_grams, "fatG": self.fat_grams, "fiberG": self.fiber_grams,
        })
    }

    pub(crate) fn per_serving(&self, servings: i32) -> Self {
        let portion = |value| per_serving(value, servings);
        Self {
            calories_kcal: portion(self.calories_kcal),
            protein_grams: portion(self.protein_grams),
            carbs_grams: portion(self.carbs_grams),
            fat_grams: portion(self.fat_grams),
            fiber_grams: portion(self.fiber_grams),
        }
    }
}

pub(crate) fn per_serving(value: f64, servings: i32) -> f64 {
    let scaled = value / f64::from(servings) * 100.0;
    // Math.round resolves halfway values toward positive infinity.
    (scaled.floor() + f64::from(scaled - scaled.floor() >= 0.5)) / 100.0
}

/// As the app names them, from those of the website.
pub(crate) fn nutrients(value: &Value) -> Value {
    json!({"caloriesKcal":value["caloriesKcal"],"proteinGrams":value["proteinG"],
           "carbsGrams":value["carbsG"],"fatGrams":value["fatG"],"fiberGrams":value["fiberG"]})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn targets_require_all_five_numbers_and_compare_before_rounding() {
        let mut stored = json!({
            "caloriesKcal": 1800, "proteinG": 100, "carbsG": 190,
            "fatG": 70, "fiberG": 22, "extra": "not part of the response",
        });
        let current = Macros::targets(stored.clone()).unwrap();
        assert_eq!(
            json!(current),
            json!({
                "caloriesKcal": 1800.0, "proteinGrams": 100.0, "carbsGrams": 190.0,
                "fatGrams": 70.0, "fiberGrams": 22.0,
            })
        );
        stored["proteinG"] = json!(100.049);
        assert!(current.same_targets(&Macros::targets(stored.clone()).unwrap()));
        stored["proteinG"] = json!(100.051);
        assert!(!current.same_targets(&Macros::targets(stored.clone()).unwrap()));
        stored["proteinG"] = json!("100");
        assert!(Macros::targets(stored).is_none());
        assert!(Macros::targets(json!([1800, 100, 190, 70, 22])).is_none());
    }

    #[test]
    fn web_recipe_uses_editor_macro_names_and_partial_servings() {
        let macros = Macros {
            calories_kcal: 154.13,
            protein_grams: 4.56,
            carbs_grams: 25.12,
            fat_grams: 1.9,
            fiber_grams: 3.0,
        };
        assert_eq!(
            macros.per_serving(3).web(),
            json!({
                "caloriesKcal": 51.38, "proteinG": 1.52, "carbsG": 8.37,
                "fatG": 0.63, "fiberG": 1.0
            })
        );
    }

    #[test]
    fn per_serving_matches_javascript_binary_rounding() {
        assert_eq!(per_serving(2.01, 2), 1.0);
        assert_eq!(per_serving(2.25, 2), 1.13);
        assert_eq!(per_serving(230.75, 3), 76.92);
    }
}
