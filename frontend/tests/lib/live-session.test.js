import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { runInNewContext } from "node:vm";

test("switching live calls clears the answer and ignores pending answers from the previous call", async () => {
  const elements = new Map();
  function element(id) {
    if (!elements.has(id)) {
      elements.set(id, {
        textContent: "", value: "", hidden: false, disabled: false, events: {},
        addEventListener(name, callback) { this.events[name] = callback; },
        getElementsByClassName() { return []; },
        querySelector() { return null; },
        classList: { toggle() {} },
      });
    }
    return elements.get(id);
  }
  const pending = [];
  const window = { __TAURI_INTERNALS__: { invoke(command, args) {
    if (command !== "live_ask") return Promise.resolve();
    return new Promise(resolve => pending.push({ resolve, session: args.session }));
  } } };
  const document = { body: element("body"), getElementById: element,
    getElementsByClassName: () => [], addEventListener() {} };
  const source = readFileSync(new URL("../../public/live.js", import.meta.url), "utf8");
  runInNewContext(source, { window, document, setInterval() {} });
  function start(session) { window.spokenLive.state({ session, recording: true, lines: [] }); }
  function ask(question) {
    element("question").value = question;
    element("ask").events.submit({ preventDefault() {} });
  }
  async function answer(item, text) {
    item.resolve({ text, model: "local" });
    await new Promise(resolve => setTimeout(resolve, 0));
  }

  start(1);
  ask("First private question");
  await answer(pending[0], "First private answer");
  expect(element("answer-text").textContent).toBe("First private answer");
  start(2);
  expect(element("answer").hidden).toBe(true);
  expect(element("answer-text").textContent).toBe("");
  ask("Second private question");
  start(3);
  ask("Third question");
  expect(pending.map(item => item.session)).toEqual([1, 2, 3]);
  await answer(pending[1], "Late second answer");
  expect(element("answer-text").textContent).toBe("");
  expect(element("send").disabled).toBe(true);
  await answer(pending[2], "Third answer");
  expect(element("answer-text").textContent).toBe("Third answer");
  expect(element("send").disabled).toBe(false);
});
