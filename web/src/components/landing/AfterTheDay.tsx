import { ServiceLogo } from "@/components/integrations/ServiceLogo";
import { landingIntegrations } from "@/lib/integrations";
import { story } from "./sample-week";
import "./after-the-day.css";

export function AppsSection() {
  return (
    <section
      className="landing-reveal text-center"
      aria-labelledby="integrations"
    >
      <h2 className="landing-title" id="integrations">
        Bring your apps along.
      </h2>
      <p className="mx-auto mt-5 max-w-lg text-muted-foreground">
        Keep logging runs, saving songs, and checking off tasks in the apps you
        already use. Connect them to Kamille to see it all in one place.
      </p>
      <ul className="mt-9 grid grid-cols-3 gap-y-7 sm:grid-cols-6">
        {Object.entries(landingIntegrations).map(([slug, name]) => (
          <li
            className="flex flex-col items-center gap-3 text-sm font-medium"
            key={slug}
          >
            <ServiceLogo slug={slug} />
            {name}
          </li>
        ))}
      </ul>
      <p className="mx-auto mt-9 max-w-xl text-balance text-sm text-muted-foreground">
        Moving in from Goodreads, StoryGraph or Letterboxd? Upload your export
        and your history comes with you. Whoever runs a Kamille server chooses
        which services it offers.
      </p>
    </section>
  );
}

export function AssistantSection() {
  const { day } = story;
  return (
    <section className="landing-reveal ask" aria-labelledby="assistant">
      <div>
        <h2 className="landing-title" id="assistant">
          Ask your own assistant.
        </h2>
        <p>
          Kamille has a connector for AI assistants that support MCP, such as
          Claude and ChatGPT. Ask about your sleep, meals, workouts, films and
          tasks, or have it log something for you.
        </p>
        <p>
          You approve each app and decide whether it can log or only read.
          Disconnect it whenever you like. It can’t see what comes from Strava
          or Spotify.
        </p>
      </div>
      <figure className="ask-chat glass-hero">
        <figcaption>
          Sophie and her assistant <span>Sample</span>
        </figcaption>
        <dl>
          <dt className="sr-only">Sophie</dt>
          <dd className="is-sophie">
            How did I sleep, and did I get enough protein today?
          </dd>
          <dt className="sr-only">Assistant</dt>
          <dd>
            You slept {day.sleep} and woke up at {day.recovery} recovery. You’ve
            logged {day.protein} of protein, just over your{" "}
            {story.targets.protein} g target.
          </dd>
          <dt className="sr-only">Sophie</dt>
          <dd className="is-sophie">
            I forgot the pasta. Move it to tomorrow?
          </dd>
          <dt className="sr-only">Assistant</dt>
          <dd>Done. “{day.task}” is due tomorrow, still in Errands.</dd>
        </dl>
      </figure>
    </section>
  );
}

export function OwnershipSection() {
  return (
    <section className="landing-reveal yours" aria-labelledby="yours">
      <h2 className="landing-title" id="yours">
        Yours to run.
      </h2>
      <dl>
        <div>
          <dt>The code is open</dt>
          <dd>
            Kamille is free software under the AGPL, version 3. Read it, change
            it and share what you make.{" "}
            <a
              href={import.meta.env.KAMILLE_SOURCE_URL}
              rel="noreferrer"
              target="_blank"
            >
              Browse the source
            </a>
          </dd>
        </div>
        <div>
          <dt>Run it at home</dt>
          <dd>
            Docker Compose starts the app, its database and its file storage on
            a machine you control. The installation guide covers the rest.
          </dd>
        </div>
        <div>
          <dt>Private where it matters</dt>
          <dd>
            Friends never see your meals, sleep, measurements or tasks. Books
            you add and films you log start out visible only to you.
          </dd>
        </div>
        <div>
          <dt>Friends, not followers</dt>
          <dd>
            Someone becomes a friend only when you both agree. Workouts and
            recipes start as friends only. Pick who sees a workout when you
            finish it, and keep any recipe to yourself.
          </dd>
        </div>
      </dl>
    </section>
  );
}
