import { createFileRoute } from "@tanstack/react-router";
import { LegalPage } from "@/components/legal/LegalPage";
import { SelfHostedTerms } from "@/components/legal/SelfHosted";
import { isHostedKamille } from "@/lib/legal";
import { legalHead } from "@/lib/legal-head";
import { TermsOfUse } from "@/components/legal/TermsOfUse";

// Every page loads this part of the file, so the text itself stays out of it.
function pageInfo() {
  return isHostedKamille()
    ? {
        title: "Terms of Use",
        description:
          "The terms for using Kamille: your account, your content, acceptable use, connected services, and why Kamille is not medical advice.",
      }
    : {
        title: "Using this server",
        description:
          "Where to ask about accounts, sharing and the rules for this self-hosted copy of Kamille.",
      };
}

export const Route = createFileRoute("/terms")({
  head: () => {
    const { title, description } = pageInfo();
    return legalHead(title, description);
  },
  component: TermsPage,
});

function TermsPage() {
  return (
    <LegalPage title={pageInfo().title}>
      {isHostedKamille() ? <TermsOfUse /> : <SelfHostedTerms />}
    </LegalPage>
  );
}
