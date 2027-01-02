import { Button } from "@/components/ui/button";

const FACTS = [
  {
    title: "You choose who sees what",
    text: "Books you add and films you log start out visible only to you. Workouts and recipes start with your friends, and you can change that for each one.",
  },
  {
    title: "Everything in one Compose file",
    text: "The database, the queue and the file storage start together with the app.",
  },
  {
    title: "No other accounts required",
    text: "Meals, workouts and tasks work before you connect a single service.",
  },
];

/** Open source, self-hosting and the privacy defaults. */
export function YoursToRun() {
  return (
    <section aria-labelledby="yours" className="tour-yours landing-reveal">
      <div>
        <h2 className="landing-title" id="yours">
          Yours to run.
        </h2>
        <p className="mt-5 text-muted-foreground">
          Kamille is open source under the AGPL. Use this server, or run your
          own with Docker.
        </p>
        <Button asChild className="mt-6" variant="outline">
          <a
            href={import.meta.env.KAMILLE_SOURCE_URL}
            rel="noreferrer"
            target="_blank"
          >
            Read the code and setup guide
          </a>
        </Button>
      </div>
      <dl>
        {FACTS.map(({ title, text }) => (
          <div key={title}>
            <dt>{title}</dt>
            <dd>{text}</dd>
          </div>
        ))}
      </dl>
    </section>
  );
}
