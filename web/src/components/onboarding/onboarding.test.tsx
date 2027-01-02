import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { useState } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { type Area, AREAS, firstStep, type Step } from "./areas";
import { EmptyState } from "./EmptyState";
import { FirstSteps, HiddenNote } from "./FirstSteps";
import { SERVERS } from "./preview/state";
import type { Done } from "./StepRunner";
import { WelcomePicker } from "./WelcomePicker";

afterEach(cleanup);

const button = (name: string | RegExp) => screen.getByRole("button", { name });
const type = (label: string, value: string) =>
  fireEvent.change(screen.getByLabelText(label), { target: { value } });
const { offers } = SERVERS.full;
const stepsFor = (...areas: Area[]) =>
  areas.map((area) => firstStep(area, offers)!);

function Steps({
  steps,
  onHide = vi.fn(),
}: {
  steps: Step[];
  onHide?: () => void;
}) {
  const [done, setDone] = useState<Record<string, Done>>({});
  return (
    <FirstSteps
      done={done}
      onDone={(id, result) => setDone({ ...done, [id]: result })}
      onHide={onHide}
      steps={steps}
    />
  );
}

describe("WelcomePicker", () => {
  const picker = (server: keyof typeof SERVERS) => {
    const onDone = vi.fn();
    const onSkip = vi.fn();
    render(
      <WelcomePicker
        name="Alex"
        offers={SERVERS[server].offers}
        onDone={onDone}
        onSkip={onSkip}
      />
    );
    return { onDone, onSkip };
  };

  it("hands over what was picked, in the app's order", () => {
    const { onDone } = picker("full");
    const go = button("Show my first steps") as HTMLButtonElement;
    expect(go.disabled).toBe(true);
    for (const name of ["Music", "Training", "Food"]) {
      fireEvent.click(screen.getByRole("checkbox", { name }));
    }
    fireEvent.click(screen.getByRole("checkbox", { name: "Food" }));
    fireEvent.click(go);
    expect(onDone).toHaveBeenCalledWith(["training", "music"]);
  });

  it("can be skipped without a pick", () => {
    const { onDone, onSkip } = picker("full");
    fireEvent.click(button("Skip, just show me the app"));
    expect(onSkip).toHaveBeenCalledOnce();
    expect(onDone).not.toHaveBeenCalled();
  });

  it("leaves out what the server can't start, and says so", () => {
    picker("none");
    expect(screen.getAllByRole("checkbox")).toHaveLength(3);
    screen.getByText(/^Reading, films & TV and music need a service/);
  });
});

describe("FirstSteps", () => {
  it("shrinks a step to a line once it is logged, and moves the focus", () => {
    render(<Steps steps={stepsFor("food", "tasks")} />);
    fireEvent.click(button("Log something you ate"));
    type("What did you eat?", "Oats with banana");
    type("Calories", "350");
    fireEvent.click(button("Log it"));
    screen.getByText("Oats with banana, 350 kcal");
    screen.getByText("1 of 2 done");
    expect(
      screen.queryByRole("button", { name: "Log something you ate" })
    ).toBeNull();
    expect(document.activeElement).toBe(
      screen.getByRole("heading", { name: "Your first steps" })
    );
  });

  it("shows four at once, and the next as one is done", () => {
    render(<Steps steps={stepsFor(...AREAS.slice(0, 5))} />);
    expect(screen.queryByText("The last film you saw")).toBeNull();
    screen.getByText("One more after these.");
    fireEvent.click(button("Connect Strava"));
    fireEvent.click(button("Pretend it’s connected"));
    screen.getByText("Strava connected");
    screen.getByText("The last film you saw");
    expect(screen.queryByText("One more after these.")).toBeNull();
  });

  it("asks for a name, and gives the focus back on Escape", () => {
    render(<Steps steps={stepsFor("tasks")} />);
    fireEvent.click(button("Add a task"));
    const input = screen.getByLabelText("What needs doing?");
    expect(document.activeElement).toBe(input);
    fireEvent.click(button("Add it"));
    expect(screen.getByRole("alert").textContent).toBe("Give it a name first.");
    fireEvent.keyDown(input, { key: "Escape" });
    expect(document.activeElement).toBe(button("Add a task"));
  });

  it("says it is finished, and can be hidden before that", () => {
    const onHide = vi.fn();
    render(<Steps onHide={onHide} steps={stepsFor("tasks")} />);
    fireEvent.click(button("Hide these for good"));
    expect(onHide).toHaveBeenCalledOnce();
    fireEvent.click(button("Add a task"));
    type("What needs doing?", "Buy oats");
    fireEvent.click(button("Add it"));
    screen.getByRole("heading", { name: "You’re set up" });
    button("Close");
  });

  it("can be brought back right after hiding", () => {
    const onUndo = vi.fn();
    render(<HiddenNote onUndo={onUndo} />);
    expect(document.activeElement).toBe(button("Undo"));
    fireEvent.click(button("Undo"));
    expect(onUndo).toHaveBeenCalledOnce();
  });
});

describe("EmptyState", () => {
  it("has one button, and does the rest quietly", () => {
    const onDone = vi.fn();
    const step = firstStep("reading", offers)!;
    render(
      <EmptyState
        actions={[step.first, ...step.others]}
        onDone={onDone}
        scene="reading"
        sentence="Add the book by your bed, and you have a shelf."
      />
    );
    fireEvent.click(button("Import from Goodreads or StoryGraph"));
    fireEvent.click(button("Not now"));
    expect(onDone).not.toHaveBeenCalled();
    fireEvent.click(button("Add a book"));
    type("Title", "Jane Eyre");
    fireEvent.click(button("Add it"));
    expect(onDone).toHaveBeenCalledWith({
      text: "Jane Eyre",
      logged: { form: "book", name: "Jane Eyre", amount: null },
    });
  });
});
