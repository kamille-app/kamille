import type { CatalogSummary } from "@/components/watching/model";
type Film = {
  title: CatalogSummary;
  acting: boolean;
  directing: boolean;
  character: string | null;
};

export type MoviePeople = {
  complete: boolean;
  directors: {
    role: "actor" | "director";
    character: string | null;
    id: number;
    name: string;
  }[];
  actors: {
    role: "actor" | "director";
    character: string | null;
    id: number;
    name: string;
  }[];
};
export type Filmography = { name: string; complete: boolean; movies: Film[] };
