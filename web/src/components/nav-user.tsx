import { BadgeCheck, Bell, ChevronDown, LogOut, User } from "lucide-react";
import { useState } from "react";
import { Link } from "@tanstack/react-router";
import { toast } from "sonner";
import { useQuery } from "@tanstack/react-query";

import { Avatar, AvatarFallback, AvatarImage } from "@/components/ui/avatar";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuGroup,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import {
  SidebarMenu,
  SidebarMenuButton,
  SidebarMenuItem,
  useSidebar,
} from "@/components/ui/sidebar";
import { useAuth } from "@/lib/auth/use-auth";
import {
  profilePictureQuery,
  profileAvatarSrc,
} from "@/lib/avatar/profile-picture";

export function NavUser({
  user,
}: {
  user: {
    name: string;
    email: string;
    avatar: string;
  };
}) {
  const { isMobile, setMenuOpen, setOpenMobile } = useSidebar();
  const { signOut, user: authUser } = useAuth();
  const [isLoggingOut, setIsLoggingOut] = useState(false);

  // Fetch profile picture with variants
  const { data: profilePictureData } = useQuery({
    ...profilePictureQuery,
    enabled: !!authUser,
  });

  const avatarUrl =
    profileAvatarSrc(profilePictureData?.picture, user.avatar, "small") ?? "";

  // On a phone the sidebar covers the page these links open.
  const closeSidebar = () => setOpenMobile(false);

  const handleSignOut = async () => {
    setIsLoggingOut(true);
    try {
      await signOut();
      toast.success("Signed out successfully");
    } catch (_error) {
      toast.error("Failed to sign out");
    } finally {
      setIsLoggingOut(false);
    }
  };

  return (
    <SidebarMenu>
      <SidebarMenuItem>
        {/* The menu opens outside the sidebar; it keeps a peek open. */}
        <DropdownMenu onOpenChange={setMenuOpen}>
          <DropdownMenuTrigger asChild>
            <SidebarMenuButton
              className="w-full px-2 data-[state=open]:bg-sidebar-accent data-[state=open]:text-sidebar-accent-foreground group-data-[collapsible=icon]:-mx-1 group-data-[collapsible=icon]:w-10 group-data-[collapsible=icon]:px-1"
              size="lg"
            >
              <Avatar aria-hidden className="h-8 w-8 shrink-0">
                <AvatarImage alt="" src={avatarUrl} />
                <AvatarFallback>
                  {user.name.charAt(0).toUpperCase()}
                </AvatarFallback>
              </Avatar>
              <span className="flex-1 truncate text-left font-medium group-data-[collapsible=icon]:sr-only">
                {user.name}
              </span>
              <ChevronDown className="ml-auto size-4 shrink-0 opacity-60 group-data-[collapsible=icon]:hidden" />
            </SidebarMenuButton>
          </DropdownMenuTrigger>
          <DropdownMenuContent
            align="end"
            className="w-(--radix-dropdown-menu-trigger-width) min-w-56"
            side={isMobile ? "top" : "right"}
            sideOffset={4}
          >
            <DropdownMenuLabel className="p-0 font-normal">
              <div className="flex items-center gap-2 px-1 py-1.5 text-left text-sm">
                <Avatar className="h-8 w-8">
                  <AvatarImage alt="" src={avatarUrl} />
                  <AvatarFallback>
                    {user.name.charAt(0).toUpperCase()}
                  </AvatarFallback>
                </Avatar>
                <div className="grid flex-1 text-left text-sm leading-tight">
                  <span className="truncate font-medium">{user.name}</span>
                  <span className="truncate text-xs">{user.email}</span>
                </div>
              </div>
            </DropdownMenuLabel>
            <DropdownMenuSeparator />
            <DropdownMenuGroup>
              <DropdownMenuItem asChild>
                {authUser?.username ? (
                  <Link
                    onClick={closeSidebar}
                    params={{ username: authUser.username }}
                    to="/u/$username"
                  >
                    <User />
                    View Profile
                  </Link>
                ) : (
                  <Link
                    onClick={closeSidebar}
                    params={{ id: authUser?.id || "" }}
                    to="/u/id/$id"
                  >
                    <User />
                    View Profile
                  </Link>
                )}
              </DropdownMenuItem>
            </DropdownMenuGroup>
            <DropdownMenuSeparator />
            <DropdownMenuGroup>
              <DropdownMenuItem asChild>
                <Link onClick={closeSidebar} to="/dashboard/settings/account">
                  <BadgeCheck />
                  Account
                </Link>
              </DropdownMenuItem>
              <DropdownMenuItem asChild>
                <Link
                  onClick={closeSidebar}
                  to="/dashboard/settings/notifications"
                >
                  <Bell />
                  Notifications
                </Link>
              </DropdownMenuItem>
            </DropdownMenuGroup>
            <DropdownMenuSeparator />
            <DropdownMenuItem
              className="text-destructive focus:text-destructive"
              disabled={isLoggingOut}
              onClick={handleSignOut}
            >
              <LogOut />
              {isLoggingOut ? "Signing out..." : "Log out"}
            </DropdownMenuItem>
          </DropdownMenuContent>
        </DropdownMenu>
      </SidebarMenuItem>
    </SidebarMenu>
  );
}
