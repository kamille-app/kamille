export type Meal = {
  id: string;
  name: string;
  kcal: number;
  protein: number;
  carbs: number;
  fat: number;
};

export const MEALS: Meal[] = [
  {
    id: "oats",
    name: "Oats and berries",
    kcal: 385,
    protein: 14,
    carbs: 62,
    fat: 9,
  },
  {
    id: "soup",
    name: "Tomato soup, bread",
    kcal: 415,
    protein: 14,
    carbs: 58,
    fat: 14,
  },
  {
    id: "yogurt",
    name: "Greek yogurt",
    kcal: 150,
    protein: 15,
    carbs: 9,
    fat: 6,
  },
];

/** One serving of the recipe on the board. */
export const PASTA: Meal = {
  id: "pasta",
  name: "Lemon basil pasta",
  kcal: 530,
  protein: 19,
  carbs: 66,
  fat: 21,
};
