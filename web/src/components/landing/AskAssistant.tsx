import { useState } from "react";
import { days } from "./sample-week";

/** The answers add up from the sample week. See `sample-week.ts`. */
const CHATS = [
  {
    question: "How was my week?",
    used: "Read sleep, food log and workouts",
    answer:
      "You slept 7 h 51 min a night on average. Friday was the shortest at 6 h 30 min, and your recovery dipped to 55% that day. You ate about 115 g of protein a day and lifted twice, 90 minutes in all.",
  },
  {
    question: "I forgot the pasta. Move it to tomorrow?",
    used: "Changed a task",
    answer: `Done. “${days[0].task}” is due tomorrow, still in Errands.`,
  },
  {
    question: "I just had half a liter of water.",
    used: "Logged water",
    answer: "Logged 500 ml. It counts toward today’s goal.",
  },
];

export function AskAssistant() {
  const [picked, setPicked] = useState(0);
  const chat = CHATS[picked];
  return (
    <section aria-labelledby="assistant" className="landing-reveal ask">
      <div>
        <h2 className="landing-title" id="assistant">
          Ask your own assistant.
        </h2>
        <p>
          Kamille has a connector for AI assistants that support MCP, such as
          Claude and ChatGPT. Ask about your sleep, meals or films, or have it
          log something for you.
        </p>
        <p>
          When it signs in, you choose whether it may log or only read. You can
          disconnect it at any time. It can’t see what comes from Strava or
          Spotify.
        </p>
      </div>
      <div className="ask-chat">
        <fieldset>
          <legend>Ask as Sophie</legend>
          {CHATS.map((item, i) => (
            <label key={item.question}>
              <input
                type="radio"
                name="sample-question"
                className="sr-only"
                checked={picked === i}
                onChange={() => setPicked(i)}
              />
              <span>{item.question}</span>
            </label>
          ))}
        </fieldset>
        <div aria-live="polite" className="ask-answer">
          <small>{chat.used}</small>
          <p>{chat.answer}</p>
        </div>
      </div>
    </section>
  );
}
