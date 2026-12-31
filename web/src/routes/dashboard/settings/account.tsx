import { createFileRoute, Link, useNavigate } from "@tanstack/react-router";
import { LoadFailure } from "@/components/LoadFailure";
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card";
import { Label } from "@/components/ui/label";
import { Input } from "@/components/ui/input";
import { Button } from "@/components/ui/button";
import { Avatar, AvatarFallback, AvatarImage } from "@/components/ui/avatar";
import { Switch } from "@/components/ui/switch";
import { useAuth } from "@/lib/auth/use-auth";
import { useLastUser } from "@/lib/auth/use-other-account";
import { MAX_NAME_LENGTH } from "@/lib/auth/name-limit";
import { isHostedKamille, LEGAL_CONTACT_EMAIL } from "@/lib/legal";
import { ChangeEmailForm } from "@/components/settings/ChangeEmailForm";
import { DeleteAccountCard } from "@/components/settings/DeleteAccountCard";
import { SignOutElsewhereCard } from "@/components/settings/SignOutElsewhereCard";
import { DownloadDataCard } from "@/components/settings/DownloadDataCard";
import { StorageUsageCard } from "@/components/settings/StorageUsageCard";
import { useState, useRef, useEffect } from "react";
import { useMutation, useQueryClient, useQuery } from "@tanstack/react-query";
import { toast } from "sonner";
import authClient from "@/lib/auth/auth-client";
import { useHasPassword } from "@/lib/auth/use-has-password";
import {
  profilePictureQuery,
  profileAvatarSrc,
} from "@/lib/avatar/profile-picture";
import { FIRST_NAME_REQUIRED, shownName } from "@/lib/auth/shown-name";
import { currentPictureVisibility } from "@/lib/avatar/picture-visibility";

type AccountSearch = {
  error?: string;
  /** Set after signing in again from the delete dialog: reopen it. */
  confirmDelete?: boolean;
};

export const Route = createFileRoute("/dashboard/settings/account")({
  validateSearch: (search: Record<string, unknown>): AccountSearch => ({
    error:
      typeof search.error === "string" && search.error.length > 0
        ? search.error
        : undefined,
    confirmDelete:
      search.confirmDelete === true ||
      search.confirmDelete === 1 ||
      search.confirmDelete === "1"
        ? true
        : undefined,
  }),
  component: AccountSettingsPage,
});

type PresignResponse = {
  fileId: string;
  key: string;
  putUrl: string;
  expiresAt: string;
  httpUrl: string;
  cdnUrl: string | null;
  s3Uri: string;
};

type CompleteResponse = {
  file: {
    id: string;
    httpUrl: string;
    cdnUrl: string | null;
    isPublic: boolean;
  };
  variants: Array<{
    variant: string;
    id: string;
    key: string;
    httpUrl: string;
    cdnUrl: string | null;
  }>;
};

type ProfilePictureResponse = {
  profilePicture: {
    id: string;
    visibility: "public" | "private";
  };
  file: {
    id: string;
    httpUrl: string;
    cdnUrl: string | null;
    isPublic: boolean;
  };
};

function emailLinkErrorMessage(code: string): string {
  if (code === "EMAIL_CHANGE_LINK_RETIRED") {
    return "That email change link no longer works. Change your email with the codes we send instead.";
  }
  if (code === "INVALID_TOKEN" || code === "TOKEN_EXPIRED") {
    return "That email link is invalid or has expired.";
  }
  return "The email change could not be completed.";
}

function AccountSettingsPage() {
  const hosted = isHostedKamille();
  const { user } = useAuth();
  const { error: emailLinkError, confirmDelete } = Route.useSearch();
  const navigate = useNavigate();
  const queryClient = useQueryClient();
  const fileInputRef = useRef<HTMLInputElement>(null);
  const [uploading, setUploading] = useState(false);

  // Form state for profile fields
  const [firstNameValue, setFirstNameValue] = useState("");
  const [lastNameValue, setLastNameValue] = useState("");
  const [usernameValue, setUsernameValue] = useState("");

  // Form state for password change
  const [currentPassword, setCurrentPassword] = useState("");
  const [newPassword, setNewPassword] = useState("");
  const [confirmPassword, setConfirmPassword] = useState("");

  // Profile picture visibility state
  const [profilePictureVisibility, setProfilePictureVisibility] = useState<
    "public" | "private"
  >("public");

  const hasPasswordAccount = useHasPassword();
  const needsUsername = Boolean(user && !user.username);

  // Fetch profile picture with variants
  const pictureQuery = useQuery({
    ...profilePictureQuery,
    staleTime: 0,
  });
  const profilePictureData = pictureQuery.data;

  const avatarUrl = profileAvatarSrc(
    profilePictureData?.picture,
    user?.image,
    "medium"
  );

  // Fill in the form when the account loads, and again only when one of these
  // changed: whoever is typing keeps the text through a lookup that failed.
  const person = useLastUser();
  const personId = person?.id;
  const { firstName, lastName } = person
    ? shownName(person)
    : { firstName: "", lastName: "" };
  const username = person?.username || "";
  useEffect(() => {
    if (personId) {
      setFirstNameValue(firstName);
      setLastNameValue(lastName);
      setUsernameValue(username);
    }
  }, [personId, firstName, lastName, username]);

  // Initialize profile picture visibility from current picture data
  useEffect(() => {
    if (profilePictureData?.picture?.visibility) {
      setProfilePictureVisibility(profilePictureData.picture.visibility);
    }
  }, [profilePictureData]);

  // Better Auth appends `error` when a verification link fails, and an old
  // email-change link lands here with EMAIL_CHANGE_LINK_RETIRED.
  useEffect(() => {
    if (!emailLinkError) {
      return;
    }
    toast.error(emailLinkErrorMessage(emailLinkError));
    navigate({
      to: "/dashboard/settings/account",
      search: {},
      replace: true,
    });
  }, [emailLinkError, navigate]);

  // Update profile mutation
  const updateProfileMutation = useMutation({
    mutationFn: async ({
      firstName,
      lastName,
      username,
    }: {
      firstName?: string;
      lastName?: string;
      username?: string;
    }) => {
      const response = await fetch("/api/profile/update", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ firstName, lastName, username }),
      });

      if (!response.ok) {
        const error = await response.json();
        throw new Error(error.error || "Failed to update profile");
      }

      return response.json();
    },
    onSuccess: () => {
      queryClient.invalidateQueries({ queryKey: ["user"] });
      toast.success("Profile updated successfully");
    },
    onError: (error: Error) => {
      toast.error(error.message || "Failed to update profile");
    },
  });

  // Handle form submission
  const handleSaveChanges = async (e: React.FormEvent) => {
    e.preventDefault();

    // The fields fill in once the account is there. Until then, empty
    // fields would clear the names.
    if (!user) {
      return;
    }

    const names = {
      firstName: firstNameValue.trim(),
      lastName: lastNameValue.trim(),
    };
    const shown = shownName(user);
    if (
      !names.firstName &&
      (shown.firstName || names.lastName !== shown.lastName)
    ) {
      toast.error(FIRST_NAME_REQUIRED);
      return;
    }

    // Validate username format if provided
    const trimmedUsername = usernameValue.trim();
    if (!trimmedUsername && user.username) {
      toast.error("Enter a username");
      return;
    }
    if (trimmedUsername && !/^[a-z0-9_-]+$/.test(trimmedUsername)) {
      toast.error(
        "Username can only contain lowercase letters, numbers, hyphens, and underscores"
      );
      return;
    }

    await updateProfileMutation.mutateAsync({
      // An empty last name clears it.
      ...names,
      username: trimmedUsername || undefined,
    });
  };

  // Change password mutation
  const changePasswordMutation = useMutation({
    mutationFn: async ({
      currentPassword,
      newPassword,
    }: {
      currentPassword: string;
      newPassword: string;
    }) => {
      const result = await authClient.changePassword({
        currentPassword,
        newPassword,
      });

      if (result.error) {
        throw new Error(result.error.message || "Failed to change password");
      }

      return result.data;
    },
    onSuccess: () => {
      setCurrentPassword("");
      setNewPassword("");
      setConfirmPassword("");
      // The server disconnected assistant apps with the change.
      queryClient.invalidateQueries({ queryKey: ["connector-grants"] });
      queryClient.invalidateQueries({ queryKey: ["connector-tokens"] });
      toast.success("Password changed. Your other devices are signed out.");
    },
    onError: (error: Error) => {
      toast.error(error.message || "Failed to change password");
    },
  });

  // Handle password change form submission
  const handleChangePassword = async (e: React.FormEvent) => {
    e.preventDefault();

    // Validate passwords match
    if (newPassword !== confirmPassword) {
      toast.error("New passwords do not match");
      return;
    }

    await changePasswordMutation.mutateAsync({
      currentPassword,
      newPassword,
    });
  };

  const presignMutation = useMutation({
    mutationFn: async (file: File): Promise<PresignResponse> => {
      const response = await fetch("/api/uploads/presign", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          contentType: file.type,
          filename: file.name,
          sizeBytes: file.size,
          category: "profile",
        }),
      });

      if (!response.ok) {
        const error = await response.json();
        throw new Error(error.error || "Failed to get presigned URL");
      }

      return response.json();
    },
  });

  const uploadMutation = useMutation({
    mutationFn: async ({ file, putUrl }: { file: File; putUrl: string }) => {
      const response = await fetch(putUrl, {
        method: "PUT",
        headers: {
          "Content-Type": file.type,
        },
        body: file,
      });

      if (!response.ok) {
        throw new Error("Failed to upload file");
      }
    },
  });

  const completeMutation = useMutation({
    mutationFn: async (fileId: string): Promise<CompleteResponse> => {
      const response = await fetch("/api/uploads/complete", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ fileId }),
      });

      if (!response.ok) {
        const error = await response.json();
        throw new Error(error.error || "Failed to complete upload");
      }

      return response.json();
    },
  });

  const setPictureMutation = useMutation({
    mutationFn: async ({
      fileId,
      visibility,
    }: {
      fileId: string;
      visibility?: "public" | "private";
    }): Promise<ProfilePictureResponse> => {
      const response = await fetch("/api/profile/set-picture", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        // The server keeps the setting of a picture it replaces, which may
        // have changed on another device since the page read it.
        body: JSON.stringify({ fileId, visibility, keepCurrent: true }),
      });

      if (!response.ok) {
        const error = await response.json();
        throw new Error(error.error || "Failed to set profile picture");
      }

      return response.json();
    },
    onSuccess: () => {
      queryClient.invalidateQueries({ queryKey: ["user"] });
      queryClient.invalidateQueries({ queryKey: ["profilePicture"] });
      toast.success("Profile picture updated");
    },
  });

  const toggleVisibilityMutation = useMutation({
    mutationFn: async ({
      fileId,
      isPublic,
    }: {
      fileId: string;
      isPublic: boolean;
    }) => {
      const response = await fetch("/api/files/toggle-visibility", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ fileId, isPublic }),
      });

      if (!response.ok) {
        const error = await response.json();
        throw new Error(error.error || "Failed to update visibility");
      }

      return response.json();
    },
    onSuccess: () => {
      queryClient.invalidateQueries({ queryKey: ["profilePicture"] });
      queryClient.invalidateQueries({ queryKey: ["user"] });
      toast.success("Visibility updated");
    },
    onError: (error: Error) => {
      toast.error(error.message || "Failed to update visibility");
      // Revert local state on error
      setProfilePictureVisibility(
        profilePictureData?.picture?.visibility || "public"
      );
    },
  });

  const handleFileSelect = async (
    event: React.ChangeEvent<HTMLInputElement>
  ) => {
    const file = event.target.files?.[0];
    if (!file) {
      return;
    }

    // Validate file size (10MB max)
    const maxSizeBytes = 10 * 1024 * 1024; // 10MB
    if (file.size > maxSizeBytes) {
      toast.error("File size must be less than 10MB");
      if (fileInputRef.current) {
        fileInputRef.current.value = "";
      }
      return;
    }

    setUploading(true);

    try {
      // Seen by the same people as the picture it replaces. The switch below
      // only decides for a first picture.
      const visibility =
        (await currentPictureVisibility(queryClient)) ??
        profilePictureVisibility;

      // Step 1: Get presigned URL
      const presignData = await presignMutation.mutateAsync(file);

      // Step 2: Upload to S3
      await uploadMutation.mutateAsync({
        file,
        putUrl: presignData.putUrl,
      });

      // Step 3: Complete upload (generate variants)
      const completeData = await completeMutation.mutateAsync(
        presignData.fileId
      );

      // Step 4: Set as profile picture
      await setPictureMutation.mutateAsync({
        fileId: completeData.file.id,
        visibility,
      });

      toast.success("Profile picture uploaded successfully");
    } catch (error) {
      toast.error(
        error instanceof Error
          ? error.message
          : "Failed to upload profile picture"
      );
    } finally {
      setUploading(false);
      if (fileInputRef.current) {
        fileInputRef.current.value = "";
      }
    }
  };

  const isLoading =
    uploading ||
    presignMutation.isPending ||
    uploadMutation.isPending ||
    completeMutation.isPending ||
    setPictureMutation.isPending ||
    toggleVisibilityMutation.isPending;

  return (
    <div className="space-y-6">
      <Card id="account-profile">
        <CardHeader>
          <CardTitle>Profile Information</CardTitle>
          <CardDescription>
            Update your account profile information and settings.
          </CardDescription>
        </CardHeader>
        <CardContent className="space-y-4">
          <form
            className="space-y-4"
            id="account-profile-form"
            onSubmit={handleSaveChanges}
          >
            <div className="flex items-center gap-6 border-b pb-4">
              <Avatar className="h-20 w-20">
                <AvatarImage alt={user?.name || "User"} src={avatarUrl} />
                <AvatarFallback>
                  {user?.name?.charAt(0).toUpperCase() || "U"}
                </AvatarFallback>
              </Avatar>
              <div className="flex-1 space-y-4">
                <div>
                  <Label htmlFor="profile-picture-upload">
                    Profile Picture
                  </Label>
                  <p className="mb-2 text-muted-foreground text-sm">
                    Upload a new profile picture. Supported formats: JPEG, PNG,
                    GIF, WebP (max 10MB)
                  </p>
                  <input
                    accept="image/jpeg,image/png,image/gif,image/webp"
                    className="hidden"
                    disabled={isLoading}
                    id="profile-picture-upload"
                    onChange={handleFileSelect}
                    ref={fileInputRef}
                    type="file"
                  />
                </div>
                <Button
                  disabled={isLoading}
                  onClick={() => fileInputRef.current?.click()}
                  size="sm"
                  type="button"
                  variant="outline"
                >
                  {isLoading ? "Uploading..." : "Choose File"}
                </Button>
                <div
                  className="flex items-center justify-between pt-2"
                  data-setting="profile-picture-visibility"
                >
                  <div className="space-y-0.5">
                    <Label
                      className="font-normal text-sm"
                      htmlFor="profile-picture-visibility"
                    >
                      Public Profile Picture
                    </Label>
                    {pictureQuery.isError && !profilePictureData ? (
                      <LoadFailure onRetry={pictureQuery.refetch}>
                        Couldn't check who can see your picture.
                      </LoadFailure>
                    ) : (
                      <p className="text-muted-foreground text-xs">
                        {!profilePictureData
                          ? "Checking who can see your picture…"
                          : profilePictureVisibility === "public"
                            ? "Your profile picture will be publicly visible"
                            : "Your profile picture will be visible only to you"}
                      </p>
                    )}
                  </div>
                  <Switch
                    checked={
                      profilePictureData !== undefined &&
                      profilePictureVisibility === "public"
                    }
                    disabled={
                      isLoading ||
                      toggleVisibilityMutation.isPending ||
                      !profilePictureData
                    }
                    id="profile-picture-visibility"
                    onCheckedChange={async (checked) => {
                      const newVisibility = checked ? "public" : "private";
                      // Update local state immediately for optimistic UI
                      setProfilePictureVisibility(newVisibility);

                      // If there's an existing picture, update its visibility immediately
                      if (profilePictureData?.picture?.fileId) {
                        try {
                          await toggleVisibilityMutation.mutateAsync({
                            fileId: profilePictureData.picture.fileId,
                            isPublic: checked,
                          });
                        } catch (_error) {
                          // Error handling is done in onError callback
                          // Local state will be reverted there
                        }
                      }
                    }}
                  />
                </div>
              </div>
            </div>
            <div className="grid gap-4 md:grid-cols-2">
              <div className="space-y-2">
                <Label htmlFor="first-name">First Name</Label>
                <Input
                  id="first-name"
                  maxLength={MAX_NAME_LENGTH}
                  onChange={(e) => setFirstNameValue(e.target.value)}
                  placeholder="John"
                  value={firstNameValue}
                />
              </div>
              <div className="space-y-2">
                <Label htmlFor="last-name">Last Name</Label>
                <Input
                  id="last-name"
                  maxLength={MAX_NAME_LENGTH}
                  onChange={(e) => setLastNameValue(e.target.value)}
                  placeholder="Doe"
                  value={lastNameValue}
                />
              </div>
            </div>
            <div className="space-y-2" data-setting="username">
              <Label htmlFor="username">Username</Label>
              <Input
                aria-describedby={needsUsername ? "username-hint" : undefined}
                autoCapitalize="none"
                autoCorrect="off"
                id="username"
                onChange={(e) => setUsernameValue(e.target.value.toLowerCase())}
                spellCheck={false}
                placeholder="johndoe"
                value={usernameValue}
              />
              {needsUsername ? (
                <p className="text-muted-foreground text-sm" id="username-hint">
                  Your profile page needs a username. Choose one and save it to
                  see your profile.
                </p>
              ) : null}
            </div>
          </form>
          <ChangeEmailForm
            currentEmail={user?.email}
            onChanged={(email) => {
              queryClient.invalidateQueries({ queryKey: ["user"] });
              toast.success(
                `Your email is now ${email}. Your other devices are signed out.`
              );
            }}
          />
          <Button
            disabled={updateProfileMutation.isPending || isLoading}
            form="account-profile-form"
            type="submit"
          >
            {updateProfileMutation.isPending ? "Saving..." : "Save Changes"}
          </Button>
        </CardContent>
      </Card>

      {hasPasswordAccount && (
        <Card id="change-password">
          <CardHeader>
            <CardTitle>Change Password</CardTitle>
            <CardDescription>
              Update your password to keep your account secure.
            </CardDescription>
          </CardHeader>
          <CardContent className="space-y-4">
            <form className="space-y-4" onSubmit={handleChangePassword}>
              <div className="space-y-2">
                <Label htmlFor="current-password">Current Password</Label>
                <Input
                  disabled={changePasswordMutation.isPending}
                  id="current-password"
                  onChange={(e) => setCurrentPassword(e.target.value)}
                  required
                  type="password"
                  value={currentPassword}
                />
              </div>
              <div className="space-y-2">
                <Label htmlFor="new-password">New Password</Label>
                <Input
                  disabled={changePasswordMutation.isPending}
                  id="new-password"
                  minLength={8}
                  onChange={(e) => setNewPassword(e.target.value)}
                  required
                  type="password"
                  value={newPassword}
                />
                <p className="text-muted-foreground text-sm">
                  Password must be at least 8 characters long
                </p>
              </div>
              <div className="space-y-2">
                <Label htmlFor="confirm-password">Confirm New Password</Label>
                <Input
                  disabled={changePasswordMutation.isPending}
                  id="confirm-password"
                  minLength={8}
                  onChange={(e) => setConfirmPassword(e.target.value)}
                  required
                  type="password"
                  value={confirmPassword}
                />
              </div>
              <p
                className="text-muted-foreground text-sm"
                data-testid="password-change-disconnects-apps"
              >
                Changing your password signs you out on every other device. The
                phone app will ask you to sign in again. It also disconnects
                assistant apps, such as Claude. You can connect them again
                afterwards.
              </p>
              <Button disabled={changePasswordMutation.isPending} type="submit">
                {changePasswordMutation.isPending
                  ? "Updating..."
                  : "Update Password"}
              </Button>
            </form>
          </CardContent>
        </Card>
      )}

      <SignOutElsewhereCard />

      <Card id="privacy-and-terms">
        <CardHeader>
          <CardTitle>Privacy and your data</CardTitle>
          <CardDescription>
            {hosted
              ? "What Kamille stores, who can see it, and the terms for using it."
              : "How this server handles your data and where to ask about its rules."}
          </CardDescription>
        </CardHeader>
        <CardContent className="space-y-3 text-sm">
          <div className="flex flex-wrap gap-2">
            <Button asChild variant="outline">
              <Link to="/privacy">
                {hosted ? "Privacy Policy" : "Privacy on this server"}
              </Link>
            </Button>
            <Button asChild variant="outline">
              <Link to="/terms">
                {hosted ? "Terms of Use" : "Using this server"}
              </Link>
            </Button>
            <Button asChild variant="outline">
              <a
                href={import.meta.env.KAMILLE_SOURCE_URL}
                rel="noreferrer"
                target="_blank"
              >
                Source code
              </a>
            </Button>
          </div>
          <section
            aria-label="Credits"
            className="space-y-2 text-muted-foreground text-sm"
          >
            <h3 className="font-medium">Credits</h3>
            <img alt="TMDB" className="w-16" src="/assets/tmdb.svg" />
            <p>
              This product uses the TMDB API but is not endorsed or certified by
              TMDB.
            </p>
            <p>
              <a className="underline" href="/notices.txt">
                Third-party notices
              </a>
              {" · "}
              <a className="underline" href="/dependencies.txt">
                Browser dependencies
              </a>
              {" · "}
              <a className="underline" href="/license.txt">
                AGPL-3.0
              </a>
            </p>
          </section>
          <p className="text-muted-foreground">
            {hosted ? (
              <>
                You can delete your account below. It erases your data and files
                for good. Disconnecting Strava erases the activities copied from
                it. Questions about your data go to{" "}
                <a
                  className="underline underline-offset-2 hover:text-foreground"
                  href={`mailto:${LEGAL_CONTACT_EMAIL}`}
                >
                  {LEGAL_CONTACT_EMAIL}
                </a>
                .
              </>
            ) : (
              <>
                You can delete your account below. Contact this server’s
                administrator about your data, backups or an unexpected
                deletion.
              </>
            )}
          </p>
        </CardContent>
      </Card>

      <StorageUsageCard />

      <DownloadDataCard />

      <DeleteAccountCard
        email={user?.email}
        openOnLoad={confirmDelete === true}
      />
    </div>
  );
}
