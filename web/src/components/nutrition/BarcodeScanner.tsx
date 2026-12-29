import { useEffect, useRef, useState } from "react";
import { Button } from "@/components/ui/button";

type BarcodeScannerProps = {
  /** Looks the code up. False when that gave no food, and scanning goes on. */
  onDetect: (code: string) => Promise<boolean>;
};

type Detector = {
  detect: (source: CanvasImageSource) => Promise<Array<{ rawValue: string }>>;
};

/** A code without a food is looked up again once it was out of sight. */
const SAME_CODE_MS = 1500;

export function BarcodeScanner({ onDetect }: BarcodeScannerProps) {
  const videoRef = useRef<HTMLVideoElement>(null);
  const onDetectRef = useRef(onDetect);
  const [error, setError] = useState<string | null>(null);
  const [manual, setManual] = useState("");
  onDetectRef.current = onDetect;
  const lookingUp = useRef(false);
  const found = useRef(false);

  /** One at a time, from the camera or typed in. */
  const lookUp = async (code: string) => {
    if (lookingUp.current) {
      return;
    }
    lookingUp.current = true;
    try {
      found.current = await onDetectRef.current(code);
    } finally {
      lookingUp.current = false;
    }
  };
  const lookUpRef = useRef(lookUp);

  useEffect(() => {
    const video = videoRef.current;
    if (!video) {
      return;
    }
    let stopped = false;
    let stream: MediaStream | null = null;
    // Turn the camera off once it is not needed: on unmount, and when
    // scanning fails after the camera has started.
    const stopStream = () => {
      for (const track of stream?.getTracks() ?? []) {
        track.stop();
      }
      stream = null;
    };

    const scan = async () => {
      try {
        stream = await navigator.mediaDevices.getUserMedia({
          video: { facingMode: { ideal: "environment" } },
          audio: false,
        });
        if (stopped) {
          stopStream();
          return;
        }
        video.srcObject = stream;
        await video.play();
        const native = (
          window as Window & {
            BarcodeDetector?: new (options?: {
              formats?: string[];
            }) => Detector;
          }
        ).BarcodeDetector;
        const detector: Detector = native
          ? new native({
              formats: ["ean_13", "ean_8", "upc_a", "upc_e", "code_128"],
            })
          : new (await import("./barcode-ponyfill")).BarcodeDetector({
              formats: ["ean_13", "ean_8", "upc_a", "upc_e", "code_128"],
            });
        let last = { code: "", seenAt: 0 };
        while (!(stopped || found.current)) {
          const codes = await detector.detect(video);
          const value = codes[0]?.rawValue?.replace(/\D/g, "");
          if (value && value.length >= 8) {
            const again =
              value === last.code && Date.now() - last.seenAt < SAME_CODE_MS;
            if (again) {
              last.seenAt = Date.now();
            } else if (!(stopped || lookingUp.current || found.current)) {
              await lookUpRef.current(value);
              last = { code: value, seenAt: Date.now() };
            }
          }
          await new Promise((resolve) => setTimeout(resolve, 300));
        }
      } catch (cause) {
        stopStream();
        if (!stopped) {
          setError(
            cause instanceof DOMException && cause.name === "NotAllowedError"
              ? "Camera access is blocked. Allow it in your browser's site settings, or enter the barcode."
              : "Camera unavailable. Enter the barcode instead."
          );
        }
      }
    };

    void scan();
    return () => {
      stopped = true;
      stopStream();
    };
  }, []);

  return (
    <div className="space-y-3">
      {error ? (
        <p className="text-muted-foreground text-sm">{error}</p>
      ) : (
        <video
          className="aspect-video w-full rounded-md bg-muted object-cover"
          muted
          playsInline
          ref={videoRef}
        />
      )}
      <form
        className="flex gap-2"
        onSubmit={(event) => {
          event.preventDefault();
          const code = manual.replace(/\D/g, "");
          if (code.length >= 8) {
            void lookUp(code);
          }
        }}
      >
        <input
          aria-label="Barcode"
          className="field-control flex h-9 w-full px-3 text-sm"
          inputMode="numeric"
          onChange={(event) => setManual(event.target.value)}
          placeholder="Enter UPC or EAN"
          value={manual}
        />
        <Button type="submit" variant="outline">
          Look up
        </Button>
      </form>
    </div>
  );
}
