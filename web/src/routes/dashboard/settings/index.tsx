import { createFileRoute, useNavigate } from "@tanstack/react-router";
import { useEffect } from "react";

/**
 * On phones, /dashboard/settings is the grouped menu (drawn by the layout).
 * On wider screens the menu sits beside the page, so open Account.
 */
export const Route = createFileRoute("/dashboard/settings/")({
  component: SettingsIndex,
});

const DESKTOP_QUERY = "(min-width: 768px)";

function SettingsIndex() {
  const navigate = useNavigate();

  useEffect(() => {
    if (window.matchMedia(DESKTOP_QUERY).matches) {
      void navigate({ to: "/dashboard/settings/account", replace: true });
    }
  }, [navigate]);

  return null;
}
