import { useProvider } from "@/lib/integrations/availability";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { createFileRoute } from "@tanstack/react-router";
import { useEffect, useState } from "react";
import { toast } from "sonner";
import { LoadFailure } from "@/components/LoadFailure";
import { MusicSharingSettings } from "@/components/music/MusicSharingSettings";
import { RecipeSharingSettings } from "@/components/recipes/RecipeSharingSettings";
import { BlockedPeople } from "@/components/social/BlockedPeople";
import { FriendPersonRow } from "@/components/social/FriendPersonRow";
import { FriendsBrowser } from "@/components/social/FriendsBrowser";
import { Button } from "@/components/ui/button";
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Textarea } from "@/components/ui/textarea";
import { WatchSharingSettings } from "@/components/watching/WatchSharingSettings";
import { useAuth } from "@/lib/auth/use-auth";
import { useLastUser } from "@/lib/auth/use-other-account";
import { profileSettingsKey } from "@/lib/social/profile-cache";

export const Route = createFileRoute("/dashboard/settings/social")({
  component: SocialSettingsPage,
});

type SocialSettings = {
  profile_visibility: "public" | "private";
  bio: string | null;
  location: string | null;
  website: string | null;
};

type Person = {
  userId: string;
  username: string | null;
  displayName: string;
  avatarUrl: string | null;
};

type FriendRequest = Person & {
  id: string;
  status: string;
  createdAt: string;
};

type RequestsResponse = {
  incoming: FriendRequest[];
  outgoing: FriendRequest[];
};

function SocialSettingsPage() {
  const { user, isLoading: isLoadingUser } = useAuth();
  const spotify = useProvider("spotify");
  // Keeps what is typed below while nobody seems signed in.
  const person = useLastUser();
  const queryClient = useQueryClient();

  // Load current settings
  const {
    data: profileData,
    isLoading: isLoadingProfile,
    error: settingsError,
  } = useQuery<{
    settings: SocialSettings;
  }>({
    // Not the public profile, which an account without a username has not.
    queryKey: profileSettingsKey(person?.id),
    queryFn: async () => {
      const response = await fetch("/api/settings/social");
      if (!response.ok) {
        throw new Error("Failed to fetch your settings");
      }
      return response.json();
    },
    enabled: !!person,
  });
  // Null until loaded: saving sends every field, so a form that starts empty
  // would erase what is stored.
  const [formData, setFormData] = useState<SocialSettings | null>(null);
  // The cards below wait for the account as well. Shown before it, they were
  // replaced by "Loading settings..." when it came, and asked for everything
  // a second time.
  const isLoadingSettings = isLoadingUser || isLoadingProfile || !formData;

  const requestsQuery = useQuery<RequestsResponse>({
    queryKey: ["social", "friend-requests"],
    queryFn: async () => {
      const response = await fetch("/api/social/friend-requests");
      if (!response.ok) {
        throw new Error("Failed to fetch friend requests");
      }
      return response.json();
    },
  });
  const requestsData = requestsQuery.data;

  useEffect(() => {
    if (profileData) {
      setFormData(profileData.settings);
    }
  }, [profileData]);

  const updateSettingsMutation = useMutation({
    mutationFn: async (data: SocialSettings) => {
      const response = await fetch("/api/settings/social", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(data),
      });

      if (!response.ok) {
        const error = await response.json();
        throw new Error(error.error || "Failed to update settings");
      }

      return response.json();
    },
    onSuccess: () => {
      toast.success("Settings updated successfully");
      queryClient.invalidateQueries({ queryKey: ["profile"] });
    },
    onError: (error: Error) => {
      toast.error(error.message || "Failed to update settings");
    },
  });

  const handleSubmit = (e: React.FormEvent) => {
    e.preventDefault();
    if (formData) {
      updateSettingsMutation.mutate(formData);
    }
  };

  return (
    <div className="flex flex-1 flex-col gap-6">
      {isLoadingSettings && !settingsError && (
        <Card>
          <CardContent>
            <p className="text-muted-foreground text-sm">Loading settings...</p>
          </CardContent>
        </Card>
      )}

      {settingsError && (
        <Card>
          <CardContent>
            <p className="text-destructive text-sm">
              Error loading settings:{" "}
              {settingsError instanceof Error
                ? settingsError.message
                : "Unknown error"}
            </p>
          </CardContent>
        </Card>
      )}

      {!(isLoadingSettings || settingsError) && (
        <>
          {/* Social Settings */}
          <Card>
            <CardHeader className="max-md:block">
              <CardTitle className="max-md:hidden">Social Settings</CardTitle>
              <CardDescription>
                Manage your profile visibility and information
              </CardDescription>
            </CardHeader>
            <CardContent>
              <form className="space-y-6" onSubmit={handleSubmit}>
                {/* Profile Visibility */}
                <div className="space-y-3" id="social-visibility">
                  <Label>Profile Visibility</Label>
                  <div className="space-y-2">
                    <div className="flex items-center space-x-2">
                      <input
                        checked={formData.profile_visibility === "public"}
                        className="h-4 w-4 shrink-0"
                        id="public"
                        name="visibility"
                        onChange={(e) =>
                          setFormData({
                            ...formData,
                            profile_visibility: e.target.value as
                              "public" | "private",
                          })
                        }
                        type="radio"
                        value="public"
                      />
                      <Label
                        className="cursor-pointer font-normal leading-snug"
                        htmlFor="public"
                      >
                        Public. Anyone can see activities you mark as public.
                      </Label>
                    </div>
                    <div className="flex items-center space-x-2">
                      <input
                        checked={formData.profile_visibility === "private"}
                        className="h-4 w-4 shrink-0"
                        id="private"
                        name="visibility"
                        onChange={(e) =>
                          setFormData({
                            ...formData,
                            profile_visibility: e.target.value as
                              "public" | "private",
                          })
                        }
                        type="radio"
                        value="private"
                      />
                      <Label
                        className="cursor-pointer font-normal leading-snug"
                        htmlFor="private"
                      >
                        Friends. Friends can see your activities.
                      </Label>
                    </div>
                  </div>
                </div>

                {/* Bio */}
                <div className="space-y-2" data-setting="bio">
                  <Label htmlFor="bio">Bio</Label>
                  <Textarea
                    id="bio"
                    maxLength={500}
                    onChange={(e) =>
                      setFormData({ ...formData, bio: e.target.value || null })
                    }
                    placeholder="Tell us about yourself..."
                    rows={4}
                    value={formData.bio || ""}
                  />
                  <p className="text-muted-foreground text-xs">
                    {(formData.bio || "").length}/500 characters
                  </p>
                </div>

                {/* Location */}
                <div className="space-y-2" data-setting="location">
                  <Label htmlFor="location">Location</Label>
                  <Input
                    id="location"
                    maxLength={100}
                    onChange={(e) =>
                      setFormData({
                        ...formData,
                        location: e.target.value || null,
                      })
                    }
                    placeholder="City, Country"
                    value={formData.location || ""}
                  />
                  <p className="text-muted-foreground text-xs">
                    {(formData.location || "").length}/100 characters
                  </p>
                </div>

                {/* Website */}
                <div className="space-y-2" data-setting="website">
                  <Label htmlFor="website">Website</Label>
                  <Input
                    id="website"
                    maxLength={2048}
                    onChange={(e) =>
                      setFormData({
                        ...formData,
                        website: e.target.value || null,
                      })
                    }
                    placeholder="https://example.com"
                    type="url"
                    value={formData.website || ""}
                  />
                  <p className="text-muted-foreground text-xs">
                    Must start with http:// or https://
                  </p>
                </div>

                <Button
                  disabled={updateSettingsMutation.isPending}
                  type="submit"
                >
                  {updateSettingsMutation.isPending
                    ? "Saving..."
                    : "Save Changes"}
                </Button>
              </form>
            </CardContent>
          </Card>

          <WatchSharingSettings />

          {spotify && user && <MusicSharingSettings userId={user.id} />}

          <RecipeSharingSettings />

          {/* Friends */}
          <Card id="friends">
            <CardHeader>
              <CardTitle>Friends</CardTitle>
              <CardDescription>
                Friends see each other's friends-only activity and updates
              </CardDescription>
            </CardHeader>
            <CardContent>
              <FriendsBrowser mode={{ kind: "self" }} />
            </CardContent>
          </Card>

          {/* Friend Requests */}
          <Card id="friend-requests">
            <CardHeader>
              <CardTitle>Friend Requests</CardTitle>
              <CardDescription>
                Requests you've received and sent
              </CardDescription>
            </CardHeader>
            <CardContent className="space-y-6">
              {requestsData?.incoming && requestsData.incoming.length > 0 && (
                <div>
                  <h2 className="mb-3 font-semibold">Received</h2>
                  <div className="space-y-3">
                    {requestsData.incoming.map((request) => (
                      <FriendPersonRow
                        key={request.id}
                        person={request}
                        relationship="incoming"
                      />
                    ))}
                  </div>
                </div>
              )}

              {requestsData?.outgoing && requestsData.outgoing.length > 0 && (
                <div>
                  <h2 className="mb-3 font-semibold">Sent</h2>
                  <div className="space-y-3">
                    {requestsData.outgoing.map((request) => (
                      <FriendPersonRow
                        key={request.id}
                        person={request}
                        relationship="requested"
                      />
                    ))}
                  </div>
                </div>
              )}

              {requestsData ? null : requestsQuery.isError ? (
                <LoadFailure onRetry={requestsQuery.refetch}>
                  Couldn't load your friend requests.
                </LoadFailure>
              ) : (
                <p className="text-muted-foreground text-sm">
                  Loading friend requests...
                </p>
              )}

              {requestsData &&
                requestsData.incoming.length === 0 &&
                requestsData.outgoing.length === 0 && (
                  <p className="text-center text-muted-foreground text-sm">
                    No friend requests
                  </p>
                )}
            </CardContent>
          </Card>

          <BlockedPeople />
        </>
      )}
    </div>
  );
}
