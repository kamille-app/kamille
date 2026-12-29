import { createFileRoute } from "@tanstack/react-router";
import { LegalPage } from "@/components/legal/LegalPage";
import { SelfHostedTerms } from "@/components/legal/SelfHosted";
import { isHostedKamille } from "@/lib/legal";
import { legalHead } from "@/lib/legal-head";
import { TermsOfUse } from "@/components/legal/TermsOfUse";

function pageInfo() {
  return isHostedKamille()
    ? {
        title: "Terms of Use",
        description:
          "The terms for using Kamille: your account, your content, acceptable use, connected services, and why Kamille is not medical advice.",
        Content: TermsOfUse,
      }
    : {
        title: "Using this server",
        description:
          "Where to ask about accounts, sharing and the rules for this self-hosted copy of Kamille.",
        Content: SelfHostedTerms,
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
  const { title, Content } = pageInfo();
  return (
    <LegalPage title={title}>
      <Content />
    </LegalPage>
  );
}
