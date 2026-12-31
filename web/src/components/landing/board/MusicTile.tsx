import { SkipBack, SkipForward } from "lucide-react";
import { useState } from "react";
import { Button } from "@/components/ui/button";
import { days } from "../sample-week";
import { Tile } from "./Tile";

/** Turns the record to the music of each day of the sample week. */
export function MusicTile() {
  const [turns, setTurns] = useState(0);
  const day = days[((turns % days.length) + days.length) % days.length];
  const initials = day.artist
    .split(" ")
    .map((part) => part[0])
    .join("");
  return (
    <Tile
      id="music"
      title="Music"
      note="Recent plays, top artists and playlists from Spotify."
    >
      <div
        aria-hidden
        className="music-record"
        data-artist={initials}
        style={{ rotate: `${turns * 120}deg` }}
      >
        <span style={{ rotate: `${turns * -120}deg` }}>{initials}</span>
      </div>
      <div className="music-now">
        <output>
          <strong>{day.artist}</strong>
          <span>
            {day.weekday}
            <br />
            {day.listening.split(" · ")[0]}
          </span>
        </output>
        <Button
          type="button"
          variant="secondary"
          size="icon-sm"
          aria-label="The day before"
          onClick={() => setTurns(turns - 1)}
        >
          <SkipBack aria-hidden />
        </Button>
        <Button
          type="button"
          variant="secondary"
          size="icon-sm"
          aria-label="The day after"
          onClick={() => setTurns(turns + 1)}
        >
          <SkipForward aria-hidden />
        </Button>
      </div>
    </Tile>
  );
}
