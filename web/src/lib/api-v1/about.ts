/**
 * `GET /api/v1/about`. A correction here reaches the app without an update.
 */
import {
  isHostedKamille,
  LEGAL_CONTACT_EMAIL,
  LEGAL_LAST_UPDATED,
  PRIVACY_PATH,
  TERMS_PATH,
} from "@/lib/legal";

/**
 * The texts for TMDB and Open Food Facts are the website's (`MoviesPage.tsx`,
 * `FoodPictures.tsx`), and a test keeps them the same. The website has none
 * for the others yet: those are proposals that the owner has to check.
 */
export const CREDITS = [
  {
    source: "tmdb",
    name: "TMDB",
    text: "This product uses the TMDB API but is not endorsed or certified by TMDB.",
    url: "https://www.themoviedb.org",
  },
  {
    source: "open_food_facts",
    name: "Open Food Facts",
    text: "Open Food Facts database (ODbL 1.0), contents (DbCL 1.0) and photos (CC BY-SA 3.0).",
    url: "https://world.openfoodfacts.org",
  },
  {
    source: "usda",
    name: "USDA FoodData Central",
    text: "Food data from USDA FoodData Central.",
    url: "https://fdc.nal.usda.gov",
  },
  {
    source: "spotify",
    name: "Spotify",
    text: "Music data and artwork from Spotify.",
    url: "https://open.spotify.com",
  },
  {
    source: "strava",
    name: "Strava",
    text: "Powered by Strava",
    url: "https://www.strava.com",
  },
  {
    source: "open_meteo",
    name: "Open-Meteo",
    text: "Weather data by Open-Meteo.com (CC BY 4.0).",
    url: "https://open-meteo.com",
  },
];

/** The Rust build consumes the same data with local URLs left relative. */
export function aboutForOrigin(origin: string) {
  const account = `${origin}/dashboard/settings/account`;
  return {
    termsUrl: `${origin}${TERMS_PATH}`,
    privacyUrl: `${origin}${PRIVACY_PATH}`,
    legalUpdatedOn: LEGAL_LAST_UPDATED,
    contactEmail: isHostedKamille(origin) ? LEGAL_CONTACT_EMAIL : null,
    website: {
      accountUrl: account,
      changeEmailUrl: `${account}#account-profile`,
      changePasswordUrl: `${account}#change-password`,
      deleteAccountUrl: `${account}#delete-account`,
      notificationsUrl: `${origin}/dashboard/settings/notifications`,
      integrationsUrl: `${origin}/dashboard/integrations`,
      aiAppsUrl: `${origin}/dashboard/settings/connectors`,
    },
    credits: CREDITS,
  };
}
