import { useEffect, useRef, useState } from "react";
import { Avatar, AvatarImage, AvatarFallback } from "@/components/ui/avatar";

// Top-level regex for performance
const WHITESPACE_REGEX = /\s+/;

export type AvatarImageProps = {
  src: string | null | undefined;
  alt?: string;
  name?: string | null;
  className?: string;
  fallbackClassName?: string;
};

/**
 * AvatarImage wrapper component with fallback initials
 *
 * Shows fallback with user initials when image fails to load.
 * Handles null/undefined URLs gracefully.
 */
export function AvatarImageComponent({
  src,
  alt,
  name,
  className,
  fallbackClassName,
}: AvatarImageProps) {
  const [hasError, setHasError] = useState(false);
  const prevSrcRef = useRef(src);

  // Reset error state when src changes
  useEffect(() => {
    if (prevSrcRef.current !== src) {
      setHasError(false);
      prevSrcRef.current = src;
    }
  });

  // Generate initials from name
  const getInitials = (fullName: string | null | undefined): string => {
    if (!fullName) {
      return "?";
    }
    const trimmed = fullName.trim();
    if (!trimmed) {
      return "?";
    }
    const parts = trimmed.split(WHITESPACE_REGEX);
    if (parts.length === 0) {
      return "?";
    }
    if (parts.length === 1) {
      return parts[0]!.charAt(0).toUpperCase() || "?";
    }
    return (parts[0]!.charAt(0) + parts.at(-1)!.charAt(0)).toUpperCase();
  };

  const initials = getInitials(name);
  const shouldShowImage = src && !hasError;

  return (
    <Avatar className={className}>
      {shouldShowImage && (
        <AvatarImage
          alt={alt || name || "Avatar"}
          className="object-cover"
          onError={() => {
            setHasError(true);
          }}
          referrerPolicy="no-referrer"
          src={src}
        />
      )}
      <AvatarFallback className={fallbackClassName}>{initials}</AvatarFallback>
    </Avatar>
  );
}
