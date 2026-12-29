import { Link } from "@tanstack/react-router";
import { ArrowRight, Link2, Settings } from "lucide-react";
import type { ReactNode } from "react";
import { Button } from "@/components/ui/button";
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card";
import { cn } from "@/lib/utils";

export function dashboardPrompts(input: {
  accountsLoading: boolean;
  hasIntegrations: boolean;
  username?: string | null;
  image?: string | null;
}): { showIntegrations: boolean; showProfile: boolean } {
  return {
    showIntegrations: !input.accountsLoading && !input.hasIntegrations,
    showProfile: !(input.username && input.image),
  };
}

export function SetupPrompts({
  showIntegrations,
  showProfile,
}: {
  showIntegrations: boolean;
  showProfile: boolean;
}) {
  if (!showIntegrations && !showProfile) {
    return null;
  }

  return (
    <div
      className={cn(
        "grid min-w-0 gap-4",
        showIntegrations && showProfile && "sm:grid-cols-2"
      )}
    >
      {showIntegrations ? (
        <Card className="h-full">
          <CardHeader>
            <div className="flex items-center gap-3">
              <div className="flex h-12 w-12 shrink-0 items-center justify-center rounded-2xl bg-primary/10">
                <Link2 className="h-6 w-6 text-primary" />
              </div>
              <div className="min-w-0 flex-1">
                <CardTitle className="text-lg">Connect Integrations</CardTitle>
                <CardDescription>
                  Get started by connecting your first integration
                </CardDescription>
              </div>
            </div>
          </CardHeader>
          <CardContent>
            <Button asChild className="w-full">
              <Link to="/dashboard/integrations">
                Connect integrations
                <ArrowRight className="ml-2 h-4 w-4" />
              </Link>
            </Button>
          </CardContent>
        </Card>
      ) : null}
      {showProfile ? (
        <Card className="h-full">
          <CardHeader>
            <div className="flex items-center gap-3">
              <div className="flex h-12 w-12 shrink-0 items-center justify-center rounded-2xl bg-primary/10">
                <Settings className="h-6 w-6 text-primary" />
              </div>
              <div className="min-w-0 flex-1">
                <CardTitle className="text-lg">Complete Your Profile</CardTitle>
                <CardDescription>
                  Add a username and avatar to personalize your profile
                </CardDescription>
              </div>
            </div>
          </CardHeader>
          <CardContent>
            <Button asChild className="w-full" variant="outline">
              <Link to="/dashboard/settings/social">
                Update profile
                <ArrowRight className="ml-2 h-4 w-4" />
              </Link>
            </Button>
          </CardContent>
        </Card>
      ) : null}
    </div>
  );
}

export function DashboardHome({
  week,
  media,
  notice,
  showIntegrations,
  showProfile,
}: {
  week: ReactNode;
  media?: ReactNode;
  /** Something the page needs did not load. */
  notice?: ReactNode;
  showIntegrations: boolean;
  showProfile: boolean;
}) {
  return (
    <div className="flex min-w-0 flex-1 flex-col gap-6">
      {week}
      {notice}
      {media}
      <SetupPrompts
        showIntegrations={showIntegrations}
        showProfile={showProfile}
      />
    </div>
  );
}
