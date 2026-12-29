/** The flows that look at every page find nothing if this one does not work. */
import { expect } from "vitest";
import { profileOf } from "./browser";
import { flow } from "./flow";
import { slipsOf } from "./looks";

const page = (content: string) => `
  <body style="margin: 0; background: white; color: black; font: 16px sans-serif">
  <style>
    button, input { background: white; color: black; border: 0; appearance: none }
    [role=switch] { width: 40px; height: 20px; padding: 0 }
  </style><main>${content}</main></body>`;

const shortened = (text: string) =>
  `<span style="display: block; width: 30px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap">${text}</span>`;

const GOOD = page(`
  <button>Save</button>
  <button style="background: linear-gradient(#036, #047); color: white">Send</button>
  <button style="width: 9px; overflow: hidden"><span class="sr-only">Close it now</span></button>
  <button disabled style="color: #ddd">Later</button>
  <button aria-label="Add"><svg fill="none" width="16" height="16"><path d="M0 0h9" stroke="#eee"/><path d="M0 8h9" stroke="#333"/></svg></button>
  <input aria-label="Name" value="Ada" />
  <button role="switch" aria-label="Loud" style="background: #06c"></button>
  <button><svg fill="none" width="16" height="16" style="color: #fe0"><path d="M0 0h9" stroke="currentColor"/></svg>My label</button>
  <button style="position: relative; padding: 9px"><svg fill="none" viewBox="0 0 50 50" style="position: absolute; inset: 0; width: 100%; height: 100%"><circle cx="25" cy="25" r="24" stroke="#eee"/></svg>25</button>
  <button>${shortened("A name somebody typed")}</button>
  <div style="overflow-x: auto; width: 100px"><div style="width: 3000px">A table</div></div>`);

const BAD = page(`
  <div style="width: 2000px">Wide</div>
  <button style="width: 40px; white-space: nowrap">Runs out of it</button>
  <button>${shortened("Shortened")}</button>
  <button style="width: 40px; white-space: nowrap">A name somebody typed</button>
  <button style="height: 12px; overflow: hidden">Two<br />lines</button>
  <button style="color: #bbb">Pale</button>
  <div style="opacity: 0.3"><button>Faded</button></div>
  <div style="background: #333"><button style="background: rgb(0 0 0 / 0.1)">Dark on dark</button></div>
  <button aria-label="Icon"><svg fill="none" width="16" height="16"><path d="M0 0h9" stroke="#ddd"/></svg></button>
  <button aria-label="Only an icon"><svg fill="none" width="16" height="16" style="color: #fe0"><path d="M0 0h9" stroke="currentColor"/></svg></button>
  <button><svg fill="none" width="16" height="16"><path d="M0 0h9" stroke="#ddd"/></svg>Not picked</button>
  <input aria-label="Value" value="Ada" style="color: #ccc" />
  <style>.hint::placeholder { color: #ccc }</style><input class="hint" placeholder="Hint" />
  <button role="switch" aria-label="Off" style="background: #ddd"></button>`);

flow(
  "looks: the check itself notices what is wrong, and only that",
  async () => {
    const tab = await (await profileOf(null)).newPage();
    await tab.setContent(GOOD);
    expect(await slipsOf(tab, ["A name somebody typed"])).toEqual([]);
    await tab.setContent(BAD);
    expect(
      (await slipsOf(tab, ["A name somebody typed"])).map(
        ({ what, where }) => `${what}: ${where}`
      )
    ).toEqual([
      'scrolls sideways: div "Wide"',
      'text is cut off: button "Runs out of it"',
      'text is cut off: button "Shortened"',
      'text is cut off: button "A name somebody typed"',
      'text is cut off: button "Two lines"',
      'text is cut off: button "Two lines"',
      'low contrast: button "Pale"',
      'low contrast: button "Faded"',
      'low contrast: button "Dark on dark"',
      'low contrast: button "Icon"',
      'low contrast: button "Only an icon"',
      'low contrast: button "Not picked"',
      'low contrast: input "Value"',
      'low contrast: input "Hint"',
      'low contrast: switch "Off"',
    ]);
  }
);
