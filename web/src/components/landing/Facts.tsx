const FACTS = [
  {
    name: "Open source",
    text: "Anyone can read, change and share the code under the AGPL license.",
  },
  {
    name: "Run it yourself",
    text: "Put Kamille on your own server with Docker Compose and keep the database there.",
  },
  {
    name: "Friends only by default",
    text: "Workouts you log start out visible to friends only, and other users never see your food log.",
  },
];

export function Facts() {
  return (
    <dl className="landing-facts">
      {FACTS.map((fact) => (
        <div key={fact.name}>
          <dt>{fact.name}</dt>
          <dd>{fact.text}</dd>
        </div>
      ))}
    </dl>
  );
}
