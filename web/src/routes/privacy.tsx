import { createFileRoute } from "@tanstack/react-router";
import { LegalPage } from "@/components/legal/LegalPage";
import { SelfHostedPrivacy } from "@/components/legal/SelfHosted";
import { isHostedKamille } from "@/lib/legal";
import { legalHead } from "@/lib/legal-head";
import { PrivacyPolicy } from "@/components/legal/PrivacyPolicy";

// Every page loads this part of the file, so the text itself stays out of it.
function pageInfo() {
  return isHostedKamille()
    ? {
        title: "Privacy Policy",
        description:
          "What Kamille stores about you, who can see it, which services receive it, and how to have your account deleted.",
      }
    : {
        title: "Privacy on this server",
        description:
          "How this server handles your data, which external services it may contact and who to ask about privacy.",
      };
}

export const Route = createFileRoute("/privacy")({
  head: () => {
    const { title, description } = pageInfo();
    return legalHead(title, description);
  },
  component: PrivacyPage,
});

function PrivacyPage() {
  return (
    <LegalPage title={pageInfo().title}>
      {isHostedKamille() ? <PrivacyPolicy /> : <SelfHostedPrivacy />}
    </LegalPage>
  );
}
