import { Plus } from "lucide-react";
import { isHostedKamille } from "@/lib/legal";

/** Every answer must be true of the code, on kamille.app and on other servers. */
const questions = (hosted: boolean) => [
  {
    ask: "Who can see what I log?",
    answer:
      "Friends never see your meals, sleep, measurements or tasks. Workouts you log and recipes start with friends only, and you can change that for each one. Books you add and films you log start with only you. Whoever runs the server can reach its database.",
  },
  {
    ask: "Do I have to connect other apps?",
    answer:
      "No. You can write down workouts, food, water, measurements and tasks in Kamille itself. Connecting an app saves you from entering things twice.",
  },
  {
    ask: "Does it work on my phone?",
    answer:
      "Yes, in the browser. You can also add Kamille to your Home Screen and open it from there.",
  },
  {
    ask: "Can I delete my account?",
    answer: hosted
      ? "Yes, in Settings under Account. That erases your data, and your files from storage. The privacy policy lists the few copies that stay behind."
      : "Yes, in Settings under Account. Ask this server’s administrator about copies in backups.",
  },
];

export function YoursToRun() {
  return (
    <section aria-labelledby="yours" className="landing-reveal yours">
      <div>
        <h2 className="landing-title" id="yours">
          Yours to run.
        </h2>
        <p>
          Kamille is free software under the AGPL, version 3. Read it, change it
          and share what you make.
        </p>
        <p>
          Docker Compose starts the app, its database and its file storage on a
          machine you control.{" "}
          <a
            href={import.meta.env.KAMILLE_SOURCE_URL}
            rel="noreferrer"
            target="_blank"
          >
            Browse the source
          </a>
        </p>
      </div>
      <div>
        {questions(isHostedKamille()).map(({ ask, answer }) => (
          <details key={ask}>
            <summary>
              {ask}
              <Plus aria-hidden />
            </summary>
            <p>{answer}</p>
          </details>
        ))}
      </div>
    </section>
  );
}
