import { createFileRoute, Link } from "@tanstack/react-router";
import { DocumentTitle } from "@/components/layout/DocumentTitle";
import { PageHeader } from "@/components/layout/PageHeader";
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card";
import { Label } from "@/components/ui/label";
import { Button } from "@/components/ui/button";
import { Avatar, AvatarFallback, AvatarImage } from "@/components/ui/avatar";
import { useAuth } from "@/lib/auth/use-auth";
import { useState, useRef } from "react";
import { useMutation, useQueryClient, useQuery } from "@tanstack/react-query";
import { toast } from "sonner";
import {
  profilePictureQuery,
  profileAvatarSrc,
} from "@/lib/avatar/profile-picture";

export const Route = createFileRoute("/dashboard/profile")({
  component: ProfilePage,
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

function ProfilePage() {
  const { user } = useAuth();
  const queryClient = useQueryClient();
  const fileInputRef = useRef<HTMLInputElement>(null);
  const [uploading, setUploading] = useState(false);

  const pictureQuery = useQuery({
    ...profilePictureQuery,
    staleTime: 0,
    enabled: !!user,
  });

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
      queryClient.invalidateQueries({ queryKey: ["profilePicture"] });
      queryClient.invalidateQueries({ queryKey: ["user"] });
      toast.success("Profile picture updated");
    },
  });

  const handleFileSelect = async (
    event: React.ChangeEvent<HTMLInputElement>
  ) => {
    const file = event.target.files?.[0];
    if (!file) {
      return;
    }

    setUploading(true);

    try {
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

      // Step 4: Set as profile picture, seen by the same people as the last.
      // Asked now, never from the cache: it may have been made private on
      // another device a minute ago.
      const { picture: current } = await queryClient.fetchQuery({
        ...profilePictureQuery,
        staleTime: 0,
      });
      await setPictureMutation.mutateAsync({
        fileId: completeData.file.id,
        visibility: current?.visibility ?? "public",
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

  const picture = pictureQuery.data?.picture;
  const currentImageUrl =
    profileAvatarSrc(picture, user?.image, "medium") || null;
  const isLoading =
    uploading ||
    presignMutation.isPending ||
    uploadMutation.isPending ||
    completeMutation.isPending ||
    setPictureMutation.isPending;

  return (
    <div className="flex min-w-0 flex-1 flex-col gap-6">
      <DocumentTitle parts={["Profile"]} />
      <PageHeader
        subtitle="Update the photo people see on your account"
        title="Profile"
      />
      <Card>
        <CardHeader>
          <CardTitle>Profile Picture</CardTitle>
          <CardDescription>
            Upload a new profile picture. It replaces the one you have.
          </CardDescription>
        </CardHeader>
        <CardContent className="space-y-4">
          <div className="flex items-center gap-4">
            <Avatar className="h-24 w-24">
              <AvatarImage
                alt={user?.name || "User"}
                src={currentImageUrl || undefined}
              />
              <AvatarFallback>
                {user?.name?.charAt(0).toUpperCase() || "U"}
              </AvatarFallback>
            </Avatar>
            <div className="space-y-2">
              <div>
                <Label htmlFor="avatar-upload">Upload Avatar</Label>
                <input
                  accept="image/jpeg,image/png,image/gif,image/webp"
                  className="hidden"
                  disabled={isLoading}
                  id="avatar-upload"
                  onChange={handleFileSelect}
                  ref={fileInputRef}
                  type="file"
                />
              </div>
              <Button
                disabled={isLoading}
                onClick={() => fileInputRef.current?.click()}
                type="button"
                variant="outline"
              >
                {isLoading ? "Uploading..." : "Choose File"}
              </Button>
            </div>
          </div>

          {picture ? (
            <p className="text-muted-foreground text-sm">
              Your profile picture is{" "}
              {picture.visibility === "public"
                ? "publicly visible"
                : "visible only to you"}
              .{" "}
              <Link
                className="underline underline-offset-2 hover:text-foreground"
                hash="profile-picture-visibility"
                to="/dashboard/settings/account"
              >
                Change this in Settings
              </Link>
            </p>
          ) : null}
        </CardContent>
      </Card>
    </div>
  );
}
