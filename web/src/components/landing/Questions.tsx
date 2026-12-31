import { Plus } from "lucide-react";
import type { ReactNode } from "react";
import { isHostedKamille } from "@/lib/legal";

/** Every answer must be true of the code, on kamille.app and on other servers. */
function questions(hosted: boolean): { ask: string; answer: ReactNode }[] {
  return [
    {
      ask: "Do I have to connect other apps?",
      answer:
        "No. You can write down workouts, food, water, measurements and tasks in Kamille itself. Connecting an app saves you from entering things twice.",
    },
    ...(hosted
      ? []
      : [
          {
            ask: "Which apps can I connect here?",
            answer:
              "That depends on this server. Its administrator chooses which services to set up.",
          },
        ]),
    {
      ask: "Who can see what I log?",
      answer:
        "Workouts you log start with friends only, and you can change that for each one. Films you log and books you add start with only you. Your food log, measurements, sleep and tasks are never shown to other users. Whoever runs the server can reach its database.",
    },
    {
      ask: "Can I bring my history?",
      answer:
        "Yes. Import your books from a Goodreads or StoryGraph export and your films from a Letterboxd export. You see what was found before anything is added.",
    },
    {
      ask: "Does it work on my phone?",
      answer:
        "Yes, in the browser. You can also add Kamille to your Home Screen and open it from there.",
    },
    {
      ask: "Can I run my own copy?",
      answer: (
        <>
          Yes. The{" "}
          <a
            href={import.meta.env.KAMILLE_SOURCE_URL}
            rel="noreferrer"
            target="_blank"
          >
            repository
          </a>{" "}
          has a Docker Compose setup and an installation guide.
        </>
      ),
    },
    {
      ask: "Can I delete my account?",
      answer: hosted
        ? "Yes, in Settings under Account. That erases your data, and your files from storage. The privacy policy lists the few copies that stay behind."
        : "Yes, in Settings under Account. Ask this server’s administrator about copies in backups.",
    },
  ];
}

export function Questions() {
  return (
    <section aria-labelledby="questions" className="landing-reveal faq">
      <h2 className="landing-title" id="questions">
        Before you start.
      </h2>
      <div>
        {questions(isHostedKamille()).map(({ ask, answer }, i) => (
          <details key={ask} open={i === 0}>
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
