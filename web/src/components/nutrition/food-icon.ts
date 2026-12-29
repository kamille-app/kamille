import {
  Apple,
  Beef,
  Carrot,
  Coffee,
  Cookie,
  CupSoda,
  Drumstick,
  Egg,
  Fish,
  Milk,
  Utensils,
  Wheat,
  type LucideIcon,
} from "lucide-react";
import {
  cleanFoodName,
  normalizeWords,
} from "@/lib/nutrition/food-picture-match";

/**
 * A quiet icon for a food without a picture, from a few words in its name.
 * The first rule that matches wins, so drinks go before the fruit that
 * flavours them. Anything else gets the plate.
 */
const RULES: Array<[RegExp, LucideIcon]> = [
  [
    /\b(?:coffee|cappuccino|latte|espresso|americano|macchiato|mocha|cortado|flat white|tea|matcha|chai|cocoa)\b/,
    Coffee,
  ],
  [
    /\b(?:soda|cola|juice|drinks?|sparkling|seltzer|water|lemonade|smoothie|shake|kombucha|tonic|beverage|beer|wine)\b/,
    CupSoda,
  ],
  [/\b(?:eggs?|omelett?e|frittata)\b/, Egg],
  [/\b(?:fish|salmon|tuna|shrimp|prawns?|cod|sushi|sardines?|tilapia)\b/, Fish],
  [/\b(?:chicken|turkey|drumsticks?|wings?|duck)\b/, Drumstick],
  [
    /\b(?:beef|steak|pork|ham|bacon|sausages?|meatballs?|burgers?|lamb|jerky|meat|salami|brisket)\b/,
    Beef,
  ],
  [/\b(?:milk|cheese|yogh?urt|cream|butter|kefir|cottage|skyr)\b/, Milk],
  [
    /\b(?:chocolate|candy|cookies?|cake|donuts?|doughnuts?|brownies?|ice cream|dessert|gummy|gummies|pastry|pie|sweets?)\b/,
    Cookie,
  ],
  [
    /\b(?:bread|toast|bagels?|croissants?|muffins?|pancakes?|waffles?|rice|oats?|oatmeal|pasta|cereal|granola|noodles?|tortillas?|wraps?|crackers?|grain|quinoa)\b/,
    Wheat,
  ],
  [
    /\b(?:apples?|bananas?|berry|berries|strawberry|strawberries|blueberries|oranges?|grapes?|mango|peach|pear|pineapple|melon|watermelon|fruit|kiwi|cherries|dates?)\b/,
    Apple,
  ],
  [
    /\b(?:salad|carrots?|broccoli|spinach|vegetables?|veggies?|tomato(?:es)?|cucumber|peppers?|lettuce|kale|potato(?:es)?|avocado|beans?|greens)\b/,
    Carrot,
  ],
];

export function foodIconFor(name: string): LucideIcon {
  const words = normalizeWords(cleanFoodName(name));
  for (const [pattern, icon] of RULES) {
    if (pattern.test(words)) {
      return icon;
    }
  }
  return Utensils;
}
