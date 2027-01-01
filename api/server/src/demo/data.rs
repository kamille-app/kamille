//! What the demo account contains. The people, musicians, films and the TV show
//! are invented. The books are real titles in the public domain.

/// Book and film catalogues use the provider's numbers as keys. These are far
/// above any number in use, so a demo row never hides or changes a real one.
pub(super) const CATALOGUE: i32 = 2_000_000_000;

pub(super) struct Food {
    pub key: &'static str,
    pub name: &'static str,
    pub serving: &'static str,
    pub grams: f64,
    /// Calories, protein, carbohydrates, fat and fiber for 100 g.
    pub per100: [f64; 5],
    pub drink: bool,
}

const fn food(
    key: &'static str,
    name: &'static str,
    serving: &'static str,
    grams: f64,
    per100: [f64; 5],
) -> Food {
    Food {
        key,
        name,
        serving,
        grams,
        per100,
        drink: false,
    }
}

pub(super) const FOODS: &[Food] = &[
    food(
        "oats",
        "Rolled oats",
        "1 bowl",
        60.0,
        [379.0, 13.2, 67.7, 6.5, 10.1],
    ),
    food(
        "yogurt",
        "Greek yogurt",
        "1 cup",
        170.0,
        [97.0, 9.0, 3.9, 5.0, 0.0],
    ),
    food(
        "berries",
        "Blueberries",
        "1 handful",
        80.0,
        [57.0, 0.7, 14.5, 0.3, 2.4],
    ),
    food(
        "honey",
        "Honey",
        "1 tablespoon",
        21.0,
        [304.0, 0.3, 82.4, 0.0, 0.2],
    ),
    food(
        "eggs",
        "Eggs",
        "2 eggs",
        100.0,
        [143.0, 12.6, 0.7, 9.5, 0.0],
    ),
    food(
        "sourdough",
        "Sourdough bread",
        "2 slices",
        90.0,
        [260.0, 9.0, 50.0, 2.0, 2.7],
    ),
    food(
        "butter",
        "Butter",
        "1 tablespoon",
        14.0,
        [717.0, 0.9, 0.1, 81.1, 0.0],
    ),
    food(
        "avocado",
        "Avocado",
        "Half",
        80.0,
        [160.0, 2.0, 8.5, 14.7, 6.7],
    ),
    food(
        "banana",
        "Banana",
        "1 banana",
        118.0,
        [89.0, 1.1, 22.8, 0.3, 2.6],
    ),
    food(
        "apple",
        "Apple",
        "1 apple",
        180.0,
        [52.0, 0.3, 13.8, 0.2, 2.4],
    ),
    food(
        "almonds",
        "Almonds",
        "1 handful",
        30.0,
        [579.0, 21.2, 21.6, 49.9, 12.5],
    ),
    food(
        "chicken",
        "Chicken breast, grilled",
        "1 piece",
        150.0,
        [165.0, 31.0, 0.0, 3.6, 0.0],
    ),
    food(
        "rice",
        "Brown rice, cooked",
        "1 cup",
        195.0,
        [123.0, 2.7, 25.6, 1.0, 1.6],
    ),
    food(
        "salad",
        "Mixed salad",
        "1 bowl",
        120.0,
        [20.0, 1.4, 3.6, 0.3, 1.8],
    ),
    food(
        "oil",
        "Olive oil",
        "1 tablespoon",
        13.5,
        [884.0, 0.0, 0.0, 100.0, 0.0],
    ),
    food(
        "feta",
        "Feta",
        "1 portion",
        40.0,
        [264.0, 14.2, 4.1, 21.3, 0.0],
    ),
    food(
        "chickpeas",
        "Chickpeas, cooked",
        "1 cup",
        164.0,
        [164.0, 8.9, 27.4, 2.6, 7.6],
    ),
    food(
        "salmon",
        "Salmon fillet",
        "1 fillet",
        140.0,
        [208.0, 20.4, 0.0, 13.4, 0.0],
    ),
    food(
        "potatoes",
        "Potatoes, boiled",
        "1 portion",
        220.0,
        [87.0, 1.9, 20.1, 0.1, 1.8],
    ),
    food(
        "broccoli",
        "Broccoli",
        "1 cup",
        150.0,
        [35.0, 2.4, 7.2, 0.4, 3.3],
    ),
    food(
        "pasta",
        "Fresh pasta",
        "1 portion",
        125.0,
        [288.0, 11.0, 55.0, 2.3, 3.2],
    ),
    food(
        "tomatoes",
        "Chopped tomatoes",
        "1 can",
        400.0,
        [21.0, 1.1, 4.0, 0.2, 1.2],
    ),
    food(
        "lentils",
        "Red lentils",
        "1 cup",
        190.0,
        [352.0, 24.6, 60.1, 1.1, 10.7],
    ),
    food(
        "coconut",
        "Coconut milk",
        "1 can",
        400.0,
        [197.0, 2.0, 2.8, 21.3, 0.0],
    ),
    food(
        "tofu",
        "Firm tofu",
        "1 block",
        200.0,
        [144.0, 15.7, 2.3, 8.7, 2.3],
    ),
    food(
        "chocolate",
        "Dark chocolate",
        "3 squares",
        25.0,
        [598.0, 7.8, 45.9, 42.6, 10.9],
    ),
    food(
        "whey",
        "Protein powder",
        "1 scoop",
        30.0,
        [380.0, 78.0, 8.0, 5.0, 1.0],
    ),
    Food {
        drink: true,
        ..food(
            "coffee",
            "Flat white",
            "1 cup",
            180.0,
            [48.0, 3.0, 4.2, 2.1, 0.0],
        )
    },
    Food {
        drink: true,
        ..food(
            "tea",
            "Green tea",
            "1 mug",
            300.0,
            [1.0, 0.0, 0.2, 0.0, 0.0],
        )
    },
];

pub(super) struct Recipe {
    pub name: &'static str,
    pub about: &'static str,
    pub minutes: (i32, i32),
    pub servings: i32,
    pub lines: &'static [(&'static str, f64)],
    pub steps: &'static [&'static str],
}

pub(super) const RECIPES: &[Recipe] = &[
    Recipe {
        name: "Red lentil dal",
        about: "Freezes well. Better the next day.",
        minutes: (10, 30),
        servings: 4,
        lines: &[
            ("lentils", 320.0),
            ("coconut", 400.0),
            ("tomatoes", 400.0),
            ("oil", 14.0),
            ("rice", 600.0),
        ],
        steps: &[
            "Rinse the lentils until the water runs clear.",
            "Simmer them with the tomatoes and 700 ml of water for 20 minutes.",
            "Stir in the coconut milk and cook for 5 more minutes. Serve with rice.",
        ],
    },
    Recipe {
        name: "Tomato pasta with feta",
        about: "Twenty minutes, one pan.",
        minutes: (5, 15),
        servings: 2,
        lines: &[
            ("pasta", 280.0),
            ("tomatoes", 400.0),
            ("feta", 100.0),
            ("oil", 20.0),
        ],
        steps: &[
            "Cook the tomatoes with the oil until thick.",
            "Boil the pasta and keep a cup of the water.",
            "Toss everything together and crumble the feta on top.",
        ],
    },
    Recipe {
        name: "Baked salmon and potatoes",
        about: "Sunday dinner on a tray.",
        minutes: (10, 35),
        servings: 2,
        lines: &[
            ("salmon", 300.0),
            ("potatoes", 500.0),
            ("broccoli", 300.0),
            ("oil", 20.0),
        ],
        steps: &[
            "Roast the potatoes with the oil at 200 °C for 20 minutes.",
            "Add the salmon and broccoli and roast for 15 minutes.",
        ],
    },
    Recipe {
        name: "Chickpea salad",
        about: "Lunch for two days.",
        minutes: (15, 0),
        servings: 2,
        lines: &[
            ("chickpeas", 330.0),
            ("salad", 200.0),
            ("feta", 80.0),
            ("avocado", 80.0),
            ("oil", 20.0),
        ],
        steps: &[
            "Drain the chickpeas.",
            "Mix everything and dress with oil and lemon.",
        ],
    },
    Recipe {
        name: "Crispy tofu rice bowl",
        about: "Press the tofu first.",
        minutes: (15, 20),
        servings: 2,
        lines: &[
            ("tofu", 400.0),
            ("rice", 400.0),
            ("broccoli", 200.0),
            ("oil", 14.0),
        ],
        steps: &[
            "Press and cube the tofu.",
            "Fry it until golden on every side.",
            "Serve over rice with the broccoli.",
        ],
    },
];

/// Shared by a friend, with foods that Kamille knows only by their numbers.
pub(super) const FRIEND_RECIPE: (&str, &str) = ("Overnight oats", "My fix for early mornings.");

pub(super) const BREAKFASTS: &[&[(&str, f64)]] = &[
    &[
        ("oats", 1.0),
        ("yogurt", 1.0),
        ("berries", 1.0),
        ("honey", 1.0),
    ],
    &[("eggs", 1.0), ("sourdough", 1.0), ("butter", 1.0)],
    &[("yogurt", 1.0), ("banana", 1.0), ("almonds", 1.0)],
    &[("sourdough", 1.0), ("avocado", 1.0), ("eggs", 1.0)],
];
pub(super) const LUNCHES: &[&[(&str, f64)]] = &[
    &[
        ("chicken", 1.0),
        ("rice", 1.0),
        ("salad", 1.0),
        ("oil", 1.0),
    ],
    &[
        ("chickpeas", 1.0),
        ("salad", 1.0),
        ("feta", 1.0),
        ("sourdough", 1.0),
    ],
    &[("sourdough", 1.0), ("chicken", 1.0), ("avocado", 1.0)],
    &[("salmon", 1.0), ("salad", 1.5), ("rice", 1.0)],
];
pub(super) const SNACKS: &[&[(&str, f64)]] = &[
    &[("apple", 1.0), ("almonds", 1.0)],
    &[("banana", 1.0), ("whey", 1.0)],
    &[("chocolate", 1.0)],
    &[("yogurt", 1.0), ("berries", 1.0)],
];

pub(super) const RUNS: &[&str] = &[
    "Run along the river",
    "Easy loop through the park",
    "Intervals by the canal",
    "Morning run before the rain",
];
pub(super) const RIDES: &[&str] = &[
    "Bike ride",
    "Out to the reservoir",
    "Evening ride",
    "Flat and fast",
];
pub(super) const LONG_RUNS: &[&str] = &["Trail run", "Long run in the hills", "Saturday long run"];
pub(super) const WALKS: &[&str] = &["Evening walk", "The long way home", "Walk after dinner"];
pub(super) const NOTES: &[&str] = &[
    "Legs felt fresh from the first kilometer.",
    "Windy, so I kept it easy.",
    "Tired today. Glad I went anyway.",
    "Best one in weeks.",
];

/// Catalogue exercise, starting weight, weekly gain, repetitions and sets.
pub(super) type Lift = (&'static str, f64, f64, u64, usize);
pub(super) const UPPER: &[Lift] = &[
    ("Bench Press (Barbell)", 37.5, 0.75, 8, 4),
    ("Bent Over Row (Barbell)", 35.0, 0.75, 9, 3),
    ("Shoulder Press (Dumbbell)", 10.0, 0.25, 10, 3),
    ("Lat Pulldown (Cable)", 40.0, 0.75, 10, 3),
    ("Pull Up", 0.0, 0.0, 5, 3),
    ("Plank", 0.0, 0.0, 60, 2),
];
pub(super) const LOWER: &[Lift] = &[
    ("Squat (Barbell)", 50.0, 1.25, 7, 4),
    ("Deadlift (Barbell)", 65.0, 1.5, 5, 3),
    ("Leg Press (Machine)", 90.0, 2.5, 10, 3),
    ("Lunge (Dumbbell)", 12.0, 0.25, 10, 3),
    ("Calf Press (Machine)", 60.0, 1.0, 12, 3),
];

/// Tasks done over the months. The project they belong to comes first.
pub(super) const DONE: &[(&str, &str, i32)] = &[
    ("home", "Pick up fresh pasta", 1),
    ("home", "Descale the kettle", 1),
    ("work", "Send the workshop agenda", 3),
    ("training", "Book a gait analysis", 2),
    ("home", "Return the library book", 1),
    ("work", "Review the pricing page copy", 2),
    ("home", "Call the landlord about the window", 3),
    ("training", "Top up the tires", 1),
    ("work", "Write up the interview notes", 2),
    ("home", "Buy a birthday card for Maya", 3),
    ("work", "Update the project timeline", 2),
    ("home", "Clean the coffee machine", 1),
    ("training", "Plan next week's sessions", 1),
    ("work", "Prepare slides for Thursday", 4),
    ("home", "Fix the bathroom shelf", 1),
    ("home", "Order cat food", 2),
    ("work", "Answer the design questions", 2),
    ("training", "Wash the running shoes", 1),
    ("home", "Take the winter coats to the cleaner", 1),
    ("work", "Book a room for the review", 2),
    ("home", "Renew the parking permit", 4),
    ("work", "Sort the feedback into themes", 2),
    ("home", "Sharpen the kitchen knives", 1),
    ("training", "Replace the bike lights", 2),
];

/// Open tasks: project, section, text, notes, priority, days from today, time and labels.
pub(super) type Open = (
    &'static str,
    Option<&'static str>,
    &'static str,
    &'static str,
    i32,
    Option<i64>,
    Option<&'static str>,
    &'static [&'static str],
);
pub(super) const OPEN: &[Open] = &[
    (
        "work",
        None,
        "Reply to the venue about dates",
        "",
        3,
        Some(-2),
        None,
        &["email"],
    ),
    (
        "home",
        None,
        "Drop off the glass recycling",
        "",
        1,
        Some(-1),
        None,
        &["errand"],
    ),
    (
        "work",
        Some("This week"),
        "Finish the outline for the workshop",
        "Two pages at most. Start with the exercise.",
        4,
        Some(0),
        Some("11:00"),
        &[],
    ),
    (
        "home",
        None,
        "Pack tomorrow's lunch",
        "",
        1,
        Some(0),
        Some("20:00"),
        &[],
    ),
    (
        "training",
        None,
        "Charge the watch",
        "",
        1,
        Some(0),
        None,
        &[],
    ),
    (
        "work",
        Some("This week"),
        "Read Tom's draft",
        "",
        2,
        Some(1),
        None,
        &["reading"],
    ),
    (
        "trip",
        Some("Before we go"),
        "Book the train to Sintra",
        "The early one has fewer people.",
        3,
        Some(2),
        None,
        &["errand"],
    ),
    ("home", None, "Repot the fern", "", 1, Some(3), None, &[]),
    (
        "work",
        Some("Later"),
        "Collect examples for the style guide",
        "",
        1,
        Some(5),
        None,
        &[],
    ),
    (
        "trip",
        Some("Before we go"),
        "Check passports",
        "",
        4,
        Some(6),
        None,
        &[],
    ),
    (
        "training",
        None,
        "Sign up for the spring half marathon",
        "",
        2,
        Some(9),
        None,
        &[],
    ),
    (
        "trip",
        Some("Before we go"),
        "Ask Maya to water the plants",
        "",
        2,
        Some(12),
        None,
        &[],
    ),
    (
        "trip",
        Some("While we are there"),
        "Tile museum",
        "",
        1,
        None,
        None,
        &[],
    ),
    (
        "trip",
        Some("While we are there"),
        "Fado in Alfama",
        "",
        1,
        None,
        None,
        &[],
    ),
    (
        "work",
        Some("Later"),
        "Tidy the shared folder",
        "",
        1,
        None,
        None,
        &[],
    ),
    (
        "inbox",
        None,
        "Podcast about sleep Tom mentioned",
        "",
        1,
        None,
        None,
        &["reading"],
    ),
    (
        "inbox",
        None,
        "Gift idea: linocut set",
        "",
        1,
        None,
        None,
        &[],
    ),
];
pub(super) const DONE_TODAY: &[(&str, &str, i32)] = &[
    ("home", "Water the balcony herbs", 1),
    ("work", "Confirm the meeting on Friday", 3),
    ("training", "Fill the water bottle", 1),
];
pub(super) const PACKING: &[&str] = &[
    "Walking shoes",
    "Charger",
    "Rain jacket",
    "Book for the train",
];

/// Title, author, year, pages.
pub(super) type Book = (&'static str, &'static str, i32, i32);
pub(super) const BOOKS: &[Book] = &[
    ("Frankenstein", "Mary Shelley", 1818, 280),
    ("The Time Machine", "H. G. Wells", 1895, 118),
    ("A Room with a View", "E. M. Forster", 1908, 256),
    ("The Moonstone", "Wilkie Collins", 1868, 528),
    ("My Ántonia", "Willa Cather", 1918, 232),
    ("Three Men in a Boat", "Jerome K. Jerome", 1889, 185),
    ("The Age of Innocence", "Edith Wharton", 1920, 305),
    ("Middlemarch", "George Eliot", 1871, 880),
    ("Walden", "Henry David Thoreau", 1854, 352),
    ("The Count of Monte Cristo", "Alexandre Dumas", 1846, 1276),
    ("Moby-Dick", "Herman Melville", 1851, 635),
    ("Dracula", "Bram Stoker", 1897, 418),
    ("Jane Eyre", "Charlotte Brontë", 1847, 532),
    ("The Secret Garden", "Frances Hodgson Burnett", 1911, 331),
    ("Around the World in Eighty Days", "Jules Verne", 1872, 252),
    ("The War of the Worlds", "H. G. Wells", 1898, 192),
];
/// How long ago each finished book was started and finished, its rating and review.
pub(super) const READ: &[(i64, i64, f64, &str)] = &[
    (118, 106, 4.5, "Sadder than I remembered, and shorter."),
    (104, 101, 4.0, ""),
    (
        99,
        88,
        4.0,
        "Funny and warm. The Florence chapters are the best.",
    ),
    (86, 62, 4.5, "I guessed wrong three times."),
    (
        60,
        49,
        5.0,
        "Beautiful. I slowed down for the last fifty pages.",
    ),
    (47, 41, 3.5, ""),
    (39, 17, 4.5, "That ending."),
];

/// Title, year, minutes, genre and a line about it. An import of somebody's film
/// diary takes a film with the same title and year without asking. So the titles
/// are invented, and long enough that no real film should have one of them.
pub(super) type Film = (&'static str, i32, i32, &'static str, &'static str);
pub(super) const FILMS: &[Film] = &[
    (
        "The Tenant of Crookstair House",
        1922,
        94,
        "Horror",
        "A clerk rents a room from a landlord who only appears after dark.",
    ),
    (
        "Full Steam to Pepperwick",
        1926,
        79,
        "Comedy",
        "A station cook chases the train that left with her stove.",
    ),
    (
        "The City Beneath Platform Zero",
        1927,
        153,
        "Science Fiction",
        "A tram inspector finds out who keeps the lights on upstairs.",
    ),
    (
        "Hold the Morning Edition, Mabel",
        1940,
        92,
        "Comedy",
        "Two reporters on rival papers have one telephone and one night.",
    ),
    (
        "Four Umbrellas in Montparnasse",
        1963,
        113,
        "Mystery",
        "A hat maker in Paris is handed the wrong umbrella three days in a row.",
    ),
    (
        "Eleven Floors to Lunch",
        1923,
        74,
        "Comedy",
        "A messenger takes the outside of the building because the lift is full.",
    ),
    (
        "What the Cellar Kept Warm",
        1968,
        96,
        "Horror",
        "Five strangers wait out a snowstorm in a farmhouse with one locked door.",
    ),
    (
        "The Ferryman Borrows a Suit",
        1927,
        94,
        "Drama",
        "A ferryman has one day in the city to say what he never said.",
    ),
    (
        "The Sleepy Projectionist's Revenge",
        1924,
        45,
        "Comedy",
        "A projectionist nods off and wakes up on the wrong side of the screen.",
    ),
    (
        "The Organist at Gull Point",
        1962,
        78,
        "Horror",
        "A musician takes a job in a pier theater that closed years ago.",
    ),
    (
        "Nine Miles Past Sundry",
        1945,
        68,
        "Crime",
        "A salesman gives a lift to the one person who knows his real name.",
    ),
    (
        "Professor Umbra's Tilted Fair",
        1920,
        76,
        "Horror",
        "A traveling fair sets up overnight, and nobody saw it arrive.",
    ),
    (
        "Gold, Beans and a Borrowed Mule",
        1925,
        95,
        "Comedy",
        "Two prospectors find everything but gold.",
    ),
    (
        "The Quiet Witness of Arles",
        1928,
        82,
        "Drama",
        "A trial, mostly in faces.",
    ),
    (
        "By Cannon to the Cheese",
        1902,
        13,
        "Science Fiction",
        "A society of bakers sets out to settle what the moon is made of.",
    ),
    (
        "Someone Below the Orchestra Pit",
        1925,
        107,
        "Horror",
        "The second violin hears a third violin.",
    ),
    (
        "Two Pilots and a Postcard from Etta",
        1927,
        144,
        "War",
        "Two friends get the same postcard from the same person.",
    ),
    (
        "I Should Like to Report Myself Missing",
        1949,
        84,
        "Crime",
        "A man walks into a police station to look for himself.",
    ),
];
/// Days ago, rating out of ten, review and whether it is a favorite.
pub(super) const WATCHED: &[(i64, i32, &str, bool)] = &[
    (115, 8, "The shadow on the stairs still works.", false),
    (
        108,
        9,
        "The train stunts are real, which I kept forgetting.",
        true,
    ),
    (97, 9, "", true),
    (90, 8, "Nobody breathes for ninety minutes.", false),
    (76, 7, "", false),
    (
        69,
        8,
        "Watched it with Maya. We both held on to the sofa.",
        true,
    ),
    (55, 7, "", false),
    (48, 10, "I didn't expect to cry at this one.", true),
    (34, 9, "", false),
    (27, 6, "Lovely organ, thin story.", false),
    (13, 7, "", false),
    (4, 8, "Every set leans the wrong way. Loved it.", false),
];
pub(super) const SHOW: (&str, i32, &str) = (
    "Lantern Bay",
    2021,
    "A lighthouse keeper's daughter comes home to a town that has stopped keeping time.",
);
pub(super) const EPISODES: [[&str; 6]; 2] = [
    [
        "The Keeper",
        "Low Tide",
        "Eleven Bells",
        "Salt",
        "The Second Boat",
        "Lights Out",
    ],
    [
        "Fog Signal",
        "A Letter from Inland",
        "The Clockmaker",
        "Storm Glass",
        "Slack Water",
        "First Light",
    ],
];

/// Artist, genre, album and songs.
pub(super) type Artist = (
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
);
pub(super) const MUSIC: &[Artist] = &[
    (
        "Paper Lanterns",
        "indie folk",
        "Slow Weather",
        &[
            "Harbour Street",
            "Slow Weather",
            "Kitchen Light",
            "Two Umbrellas",
        ],
    ),
    (
        "Nora Vale",
        "singer-songwriter",
        "Small Hours",
        &[
            "Small Hours",
            "Letter to October",
            "Blue Kettle",
            "Half Past",
        ],
    ),
    (
        "The Quiet Engines",
        "post-rock",
        "Night Freight",
        &["Night Freight", "Signal Box", "Long Platform"],
    ),
    (
        "Copper Tide",
        "electronic",
        "Undertow",
        &["Undertow", "Glass Coast", "Seven Fathoms", "Drift"],
    ),
    (
        "Ines Marlow Trio",
        "jazz",
        "After the Rain",
        &["After the Rain", "Corner Table", "Walking Home"],
    ),
    (
        "Velvet Ferns",
        "dream pop",
        "Greenhouse",
        &["Greenhouse", "Moth", "Sunday Ceiling"],
    ),
    (
        "Kestrel & Pine",
        "folk",
        "The Map Room",
        &["The Map Room", "Ridge Line", "Wool Coat"],
    ),
    (
        "Static Orchard",
        "alternative",
        "Loud Fruit",
        &["Loud Fruit", "Fast Shoes", "Weekend Static", "Windfall"],
    ),
];
pub(super) const PLAYLISTS: &[(&str, &str)] = &[
    ("Easy miles", "Nothing faster than 160 beats a minute."),
    ("Cooking on Sunday", ""),
    ("Deep work", "No words."),
];

pub(super) struct Friend {
    pub first: &'static str,
    pub last: &'static str,
    pub handle: &'static str,
    /// Days ago, sport, title, note, minutes, meters.
    pub activities: &'static [(i64, &'static str, &'static str, &'static str, i64, i64)],
    /// Index into the films, days ago, rating, review.
    pub films: &'static [(usize, i64, i32, &'static str)],
    /// Index into the books, days ago finished, rating, review.
    pub books: &'static [(usize, i64, f64, &'static str)],
}
pub(super) const FRIENDS: &[Friend] = &[
    Friend {
        first: "Maya",
        last: "Lindqvist",
        handle: "maya",
        activities: &[
            (1, "ride", "Coffee ride", "Two bakeries, 31 km.", 88, 31_200),
            (4, "run", "Lunch run", "", 27, 5_000),
            (
                8,
                "hike",
                "Up to the old fort",
                "Fog the whole way, then sun at the top.",
                164,
                9_800,
            ),
            (12, "ride", "Commute, the scenic version", "", 41, 14_300),
            (
                19,
                "ride",
                "First century of the year",
                "Everything hurts. Ten out of ten.",
                262,
                100_400,
            ),
            (26, "run", "Parkrun", "", 26, 5_000),
        ],
        films: &[(4, 6, 9, "The coats! The rooftops!"), (12, 22, 8, "")],
        books: &[(12, 15, 5.0, "Third time. Still perfect.")],
    },
    Friend {
        first: "Tom",
        last: "Okafor",
        handle: "tom",
        activities: &[
            (0, "run", "Slow and steady", "", 38, 6_100),
            (
                2,
                "run",
                "Hill repeats",
                "Eight of them. The last two were mostly walking.",
                46,
                7_400,
            ),
            (5, "walk", "Dog walk, extended", "", 57, 4_600),
            (9, "run", "Tempo by the harbour", "", 41, 8_200),
            (16, "run", "Half marathon training, week 6", "", 82, 15_000),
            (
                24,
                "run",
                "Back after a cold",
                "Took it very easy.",
                31,
                4_800,
            ),
        ],
        films: &[(6, 10, 8, "Do not go into the basement.")],
        books: &[(11, 7, 4.0, "Mostly train timetables, and I loved it.")],
    },
];
pub(super) const CHEERS: &[&str] = &[
    "Nice one!",
    "That's a great pace.",
    "Save some energy for Saturday!",
    "Jealous of that weather.",
    "You're getting quick.",
    "Coffee after the next one?",
];
