// SPDX-License-Identifier: MPL-2.0
//
// The page a new poll is written on closes only once Rust took the poll:
// one that is not complete stays there, with what is missing.

import { expect, open, test } from "nsh/test";
import snapshot from "../ios/MothrixTests/Fixtures/snapshot.json";

test("an incomplete poll stays on its page with Rust's problem, and a made one closes it", async () => {
  const app = await open("entries/new-poll.tsx", { host: { handlers: { ready: null, act: null } } });
  await app.host.send("event", JSON.stringify(snapshot));
  const sent = () =>
    app.host
      .posts()
      .filter((post) => post.name === "act")
      .map((post) => JSON.parse(String(post.data)))
      .filter((action) => action.type === "create_poll");
  const answer = (asked: number, problem: string | null) =>
    app.host.send("event", JSON.stringify({ type: "poll_made", asked, problem }));
  await app.press("text:Create");
  await app.waitUntil(() => sent().length === 1);
  expect(app.shows("text:the page is done")).toBe(false);
  // Pressed again before the answer: one poll.
  await app.press("text:Create");
  expect(sent()).toHaveLength(1);
  await answer(sent()[0].asked, "A poll needs a question.");
  await app.waitFor("text:A poll needs a question.");
  expect(app.shows("text:the page is done")).toBe(false);
  await app.press("text:Create");
  await app.waitUntil(() => sent().length === 2);
  expect(app.shows("text:A poll needs a question.")).toBe(false);
  await answer(sent()[1].asked, null);
  await app.waitFor("text:the page is done");
});
